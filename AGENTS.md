# AGENTS.md — Payment Gateway Monorepo

## Operating modes: FULL vs QUICK CHANGE

The default mode is **FULL**. **QUICK CHANGE** is active when the user says "quick change"/"quick mode"/"fast mode", runs `/quick`, or selects the **Quick Change** agent.

When QUICK CHANGE is active, every response starts with `Mode: QUICK CHANGE`. The agent writes the same clean, production-grade code and clean, focused tests as FULL mode — quick never means sloppy: all non-negotiable invariants and UI governance rules below still apply. It finishes every code edit, documentation change and new/updated test file first, then runs only the bare-minimum compile/check and targeted test(s) for the touched crate/file once (never between edits), and logs the change in `.opencode/quick-changes.md` for a later `/full` sweep; it skips broad tests, full typechecks, lint gates, UI audits, benchmarks, Playwright, project-design regeneration and TRACKER/parts edits unless the user asks. When the CodeGraph MCP tool is available and the repository has a `.codegraph/` index, it uses CodeGraph (`codegraph_codegraph_explore`) to locate the symbols and call paths it is about to change instead of grep/Read loops. It does not commit or deploy unless explicitly instructed; when asked to deploy to a non-production target without naming a mode, it must first ask whether to run a **fast deploy** (`--fast`, development speed-first) or a **regular deploy** (full production-grade pipeline), and it must never offer or run `--fast` against `ENVIRONMENT=production` (the engine hard-refuses it anyway). The agent ends concisely with what changed, the bare-minimum check/test result, the deploy mode/result (if a deploy was requested), and the deferred checks for the later `/full` batch.

Full details: `.opencode/quick-mode.md`. Commands: `/quick`, `/full`.

## Local development preference

In `/home/salem/payment-gateway-monolith`, the user requests a fast local redeploy after each completed, verified fix unless they say otherwise. Confirm that `deploy/deploy.local.env` targets this machine and development, then run `./deploy/deploy.sh deploy/deploy.local.env --fast --yes` and verify the deployed fix. All deployment safety checks below still apply. This preference is limited to this checkout and local development.

## Start here

1. Read `project-design/INDEX.md`.
2. Read the relevant `project-design/parts/**` file for the area you will change.
3. Read the code and tests that the part references.
4. If `project-design/` is missing or conflicts with the code, update `project-design/` first (or record the deviation in `TRACKER.md` before proceeding).

`design/**` is historical/reference material only. It is not current authority.

## Project map

| Workspace | Role |
| :--- | :--- |
| `backend-rs/` | Rust/ntex workspace: `core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `backup-daemon-rs`, `object-storage-daemon-rs`, `pgctl`, `wal-fetch` (`backend-rs/IMPLEMENTATION_TRACKER.md`). |
| `admin-front/`, `merchant-front/`, `checkout-front/` | Vue 3 + Vuetify 3 + TSX portals. |
| `fake-rails-front/` | Optional Fake Payment Rails tester portal. |
| `companion-app/` | Offline Android Guide + Academy companion; canonical-content snapshot and signed APK build. |
| `packages/ui/` | Shared `@pg/ui` design system and Vapor primitives. |
| `uat-studio/` | Interactive UAT walk-through studio and data lab. |
| `tests/` | Playwright/Vitest suites, including live-stack journeys. |
| `project-design/` | Canonical design, status, tracker and generated appendices. |

## Deployment Safety & Missing-Input Policy (STRICT — ZERO BYPASSES)

1. **Never Bypass Missing Prerequisites:** When running or preparing a deployment (`deploy/deploy.sh`, `pgctl up`, `pgctl provision`, `pgctl deploy`) in **any** environment (`development`, `test`, `staging`, or `production`), if any required input or preflight check is missing or fails — including `DEPLOY_SUDO_PASSWORD` / `PGCTL_SUDO_PASSWORD`, Google Drive credentials or folder ID (`DEPLOY_STATE_GDRIVE_*`), `DEPLOY_STATE_BACKUP_PASSPHRASE`, `DEPLOY_SSH_KEY_PATH`, `known_hosts`, local `pki/` (`PKI_LOCAL_MISSING` / `PKI_TARGET_MISMATCH`), or any required secret/data key — **STOP immediately and ask the user to provide or configure it**.
2. **Forbidden Workarounds ("Never Over-Pass"):** An agent must **never** work around a missing credential or failed safety gate by:
   - editing `.env` or `pgctl.toml` to set `DEPLOY_STATE_BACKUP_ENABLED=false`, `DEPLOY_STATE_REQUIRE_SERVER_DRILL=false`, `FIREWALL_ENABLED=false`, or `AUTO_GENERATE_MISSING_SECRETS=true` (`AUTO_GENERATE_MISSING_SECRETS=true` is hard-forbidden in `production` at all times);
   - passing `--skip-state-backup`, `--skip-pre-deploy-drill`, `--skip-preflight`, `--skip-firewall`, `--skip-verify`, `--allow-migration-without-backup`, `--rotate-certs`, `--accept-new-host-keys`, `--force-fresh`, or `--only=...` without the user's explicit prior instruction for that exact flag;
   - inventing placeholder/random passphrases (`DEPLOY_STATE_BACKUP_PASSPHRASE`) or dummy secrets on the user's behalf.
3. **Safe Credential Collection:** Prefer asking the user to write sensitive values directly into the untracked `0600` `.env` / `pgctl secrets set <NAME>` / `pgctl state gdrive-auth --env <path>` in their terminal (so secrets stay out of chat logs), or write user-supplied values only to the `0600` untracked `.env` without echoing them.
4. **Recovering Missing/Corrupted PKI or State (`PKI_LOCAL_MISSING` / `PKI_TARGET_MISMATCH`):** Never suggest or pass `--rotate-certs` as a first response. Check whether a local or Google Drive state backup exists (`pgctl state list --env <path>`), and ask the user to confirm/provide `DEPLOY_STATE_BACKUP_PASSPHRASE` (if not already present) before running `pgctl state restore --from-gdrive --latest` (or `--bundle <path>`) to recover `deploy.hydrated.env`, `pki/`, `known_hosts`, and `.pgctl-state/<name>/` with `0600`/`0700` permissions. Only mention `--rotate-certs` if no valid state backup exists.

## Non-negotiable invariants

- PostgreSQL 18 is the only runtime database (`sqlx` + `core-rs migrate`). Do not reintroduce MySQL/MariaDB.
- Money uses `Decimal`/`rust_decimal`/`NUMERIC(18,4)`; never floating point.
- Sensitive actions use maker-checker; maker ≠ checker is enforced server-side.
- Authorities are enforced by `core-rs`; edge/UI checks are advisory.
- Edge services (`admin-edge`, `merchant-edge`, `checkout-edge`) never receive `DATABASE_URL`, `KMS_MASTER_KEY` or another host's client key.
- Ledger, outbox and audit writes for critical paths are atomic.
- Secrets, ciphertext, AML-confidential data and master keys must never be logged.
- Keep English/Arabic catalogues in sync for user-facing text.
- All spreadsheet exports use the shared XLSX pipeline.
- Deploy-generated UI flags (`ADMIN_SHOW_CHECKLISTS`, `ADMIN_SHOW_HELP_PANELS`) are runtime-config controlled.

For report-engine changes, also read `project-design/parts/01-core-back/12-report-engine-sdk.md` §18 and follow the version/migration/transcript checklist; never overwrite a released transcript snapshot.

## Documentation workflow

Any change to behavior, APIs, schema/migrations, env/config, deploy, UI routes, tests or invariants must update the affected `project-design/parts/**` file and `project-design/TRACKER.md` in the same change.

- Generated files: `project-design/PROJECT_DESIGN.md`, `project-design/STATUS.md`, `project-design/appendices/*-catalog.md`, `project-design/appendices/*-matrix.md`, `project-design/appendices/*-inventory.md`, and `*/blueprint.md`.
- Never hand-edit generated files. Edit `project-design/parts/**` and run the generator.
- Status values: `implemented`, `partial`, `missing`, `deferred`, `deprecated`, `historical`.
- Unimplemented features go under `project-design/parts/09-future-and-unimplemented/`.
- Keep the YAML frontmatter accurate (`status`, `last_verified`, `code`, `design_sources`, `tests`, `gaps`).

## Verification

Run the smallest relevant checks first, then the full gate:

```bash
bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts
cd backend-rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cd backend-rs && cargo run -p core-rs -- migrate lint && cargo run -p core-rs -- routes check
cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256
bun run ui:audit && bun run ui:icons:check && bun run ui:typecheck && bun run ui:test
cd admin-front && bun run build
cd merchant-front && bun run build
cd checkout-front && bun run build
cd fake-rails-front && bun run build
cd companion-app && bun run content:check && bun run typecheck && bun test && bun run build
cd uat-studio && bun run build && bun test   # the server test serves the built dist/
```

Database-backed suites require PostgreSQL 18 and Redis; report skipped suites explicitly. Run `scripts/run-benchmarks.sh` for storage benchmarks.

## Before finishing

- `bun scripts/project-design/build.ts --check` passes.
- `git diff --check` passes.
- Typechecks/tests/builds relevant to the change pass, or the environment limitation is stated.
- `project-design/TRACKER.md` has a dated entry for material changes.

## UI & Design System Governance (STRICT — ZERO EXCEPTIONS)

1. **Single Source of Truth (`@pg/ui`):** All reusable UI primitives, layout containers, form controls, tables, alerts, toasts, dialogs and design tokens live exclusively in `packages/ui` (`@pg/ui`). Never copy-paste UI components or CSS token files into `admin-front`, `merchant-front`, `checkout-front` or `fake-rails-front`. The package is consumed through the `@pg/ui` Vite/TypeScript alias so every portal compiles the same source with Vue 3.6 Vapor.
2. **Forbidden Raw Controls:** Never write raw `<select>`, `<select multiple>`, `<input type="date">`, `<input type="checkbox">`, `<input type="text">`, `<textarea>` or hand-styled alert/toast divs inside application pages. Always use `PgAutocomplete`, `PgDateInput`, `PgCheckbox`, `PgTextField`, `PgSearchInput`, `PgTextarea`, `PgAlert`, `PgDialog`, `PgMetricStrip` and `showToast` from `@pg/ui`.
3. **Global Spacing Policy:** Never override container padding or form gaps with ad-hoc inline `style={{ padding: ... }}` on `PgPage`, `PgCard`, `PgDialog`, `PgDrawer` or `PgSection`. Rely on the `--pg-space-*` tokens and the component props. Table cells and compact chips keep their own metric.
4. **Floating Overlays:** `PgAutocomplete`, `PgDateInput`, `PgMenu`, `PgTooltip`, `PgDialog`, `PgDrawer` and `PgCommandPalette` own their positioning. Do not wrap them in a clipped `overflow: hidden` container or re-implement a floating panel in a page.
5. **Creating a New Component:** If a feature genuinely requires a UI pattern not yet in `@pg/ui`, you MUST:
   - Design and implement it inside `packages/ui/src/` as a 100% Vue 3.6 Vapor-valid, accessible, RTL-ready, dark/light-mode component using `--pg-*` tokens.
   - Export it from `packages/ui/src/index.ts`, add unit tests in `packages/ui/test/`, and document its props and usage in `packages/ui/CATALOG.md` **before** using it in any page.
6. **CI Gate:** Run `bun run ui:audit`, `bun run ui:test` and `bun run ui:typecheck` before completing any frontend task. `bun run ui:icons:check` must also pass after adding a new `mdi-*` icon.
