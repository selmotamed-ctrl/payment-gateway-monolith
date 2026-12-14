## Operating modes: FULL vs QUICK CHANGE

OpenCode has two working modes for this repository. The default is **FULL**.

**QUICK CHANGE** is active when any of these is true:

- the user says "quick change", "quick mode", "fast mode", or similar;
- the user runs the `/quick` command;
- the **Quick Change** agent is selected in the OpenCode TUI.

When QUICK CHANGE is active, every assistant response starts with:

```text
Mode: QUICK CHANGE
```

### Quick does not mean sloppy

QUICK CHANGE writes the same clean, production-grade code and clean, focused tests as FULL mode. It never relaxes an invariant to move faster:

- PostgreSQL 18 only (`sqlx` + `core-rs migrate`);
- money is `Decimal`/`rust_decimal`/`NUMERIC(18,4)`, never floating point;
- sensitive actions use server-side maker-checker with maker ≠ checker;
- `core-rs` enforces authorities; edge and UI checks stay advisory;
- edges never receive `DATABASE_URL`, `KMS_MASTER_KEY` or another host's client key;
- ledger, outbox and audit writes for critical paths stay atomic;
- no secrets, ciphertext, AML-confidential data or master keys in logs;
- English/Arabic catalogues stay in sync for user-facing text;
- all spreadsheet exports use the shared XLSX pipeline;
- **every** `@pg/ui` governance rule applies (no raw controls, no ad-hoc container padding, no clipped floating overlays, new primitives documented in `packages/ui/CATALOG.md` first).

### Locate code with CodeGraph first

QUICK CHANGE is speed-first on understanding as well as verification: before a grep/find + Read loop, try one CodeGraph lookup. Use it **only** when both are true:

- the CodeGraph MCP tool is available in the session (typically `codegraph_codegraph_explore`; if it is listed as deferred, load it by name through tool search first);
- this repository is indexed, i.e. a `.codegraph/` directory exists at the repo root.

One `codegraph_codegraph_explore` call returns the relevant symbols' verbatim source **plus** the call paths between them, which usually replaces several search/Read round-trips. Queries can be symbol names, file names, short code terms, or a natural-language question such as "how does checkout initiate work". Name the symbols or files you are about to change so the edit context comes back in the same call.

If the tool is not installed or there is no `.codegraph/` directory, skip it silently and fall back to grep/find + Read — never block on it, and never run `codegraph init` yourself (indexing is the user's decision).

### Batch writes, then verify once

Finish **every** code edit, documentation change and new/updated test file before running any build, typecheck, compile or test command. Never interleave verification between edits.

After all edits are complete, run **only** the bare-minimum row(s) below for the touched area — once. Never run broad workspace commands in QUICK CHANGE.

| Area touched | Bare-minimum compile / typecheck | Bare-minimum test command | Deferred to `/full` |
| :--- | :--- | :--- | :--- |
| Rust crate (`backend-rs/crates/<pkg>`) | `cargo check -p <pkg> --tests` | `cargo nextest run -p <pkg> -E 'test(<filter>)'` (fallback `cargo test -p <pkg> <filter> -- --nocapture`) | `cargo fmt --check`, `cargo clippy --workspace`, `cargo test --workspace`, golden-vector manifest |
| Rust binary (`backend-rs/bins/<bin>`) | `cargo check -p <bin> --tests` | `cargo nextest run -p <bin> -E 'test(<filter>)'` | Full workspace tests, `migrate lint`, `routes check` |
| SQL migration (`backend-rs/db/**`) | `cargo check -p core-rs` | `cargo run -p core-rs -- migrate lint` (only when migration files changed) | Full live-DB migration / rollback suite |
| Frontend portal (`*-front/`) | `bun run build:fast` in the touched portal | `bun test <touched-test-file>` or `npx vitest run <touched-test-file>` | `vue-tsc --build`, `ui:audit`, `ui:icons:check`, Playwright E2E |
| Shared UI (`packages/ui/`) | `bun run typecheck` (scoped to `packages/ui`) | `bun test <touched-test-file>` in `packages/ui` | Cross-portal builds, `ui:audit`, `ui:icons:check` |
| `uat-studio/` or `companion-app/` | `bun run build` in the touched package | `bun test <touched-test-file>` | Full package test suite, `content:check` |
| OpenCode / deploy scripts | `bash -n <script>` / `cargo check -p pgctl --tests` | Targeted `pgctl` unit test(s) or `bun test tests/unit/deploy-launcher.test.ts` | Full `tests/unit/` suite, `project-design/build.ts --check` |

QUICK CHANGE also skips, and records as deferred for `/full`:

- broad unit/integration/e2e suites and every workspace-wide Vitest/Playwright run;
- `cargo fmt --check`, `cargo clippy`, full workspace typechecks, lint gates, UI audit and icon gates;
- benchmarks, stress runs and benchmark reports;
- `project-design` regeneration, `project-design/parts/**` edits and `project-design/TRACKER.md` entries, unless the user asks;
- committing (`git commit`) and deploying (`deploy.sh` / `pgctl`), unless the user explicitly instructs it.

### Deploy mode prompt: fast vs regular

Do not commit or deploy unless explicitly instructed. When the user asks to deploy to a target environment in QUICK CHANGE and has not already specified **fast** or **regular**, pause and ask:

> **Deploy mode for `<target-env>`:**
>
> 1. **Fast deploy (development)** — skips production optimizations, uses `[profile.fast-deploy]`, unminified portal builds, delta upload, parallel restart and a fast smoke check (non-production only).
> 2. **Regular deploy** — full production-grade 16-stage `pgctl up` release pipeline.
>
> Which mode should I use?

The exact commands are:

- Fast: `./deploy/deploy.sh <env> --fast --yes` (or `./scripts/deploy-localhost.sh --fast`)
- Regular: `./deploy/deploy.sh <env> --yes` (or `./scripts/deploy-localhost.sh`)

Report the selected mode, elapsed time, changed tiers, and the smoke/health result.

### Production & missing-input guardrail

Before asking or executing, inspect the target `.env` / `pgctl.toml` for `ENVIRONMENT=production` (or `environment = "production"`). A production target **must never** be offered or run with `--fast`, `AUTO_GENERATE_MISSING_SECRETS=true`, `DEPLOY_STATE_BACKUP_ENABLED=false`, `--skip-state-backup`, or `--skip-pre-deploy-drill`: `pgctl` hard-refuses all of them on production even with `--i-know-what-i-am-doing`. Inform the user that production targets only permit a regular deploy and ask for confirmation before running it.

In **all** environments (`development`, `staging`, and `production`), if `pgctl` stops with `[INPUT_REQUIRED]` or a missing credential (`DEPLOY_SUDO_PASSWORD`, `DEPLOY_STATE_GDRIVE_*`, `DEPLOY_STATE_BACKUP_PASSPHRASE`, `DEPLOY_SSH_KEY_PATH`, `known_hosts`, or `pki/`), **STOP and ask the user** — never bypass with `--skip-*`, `--rotate-certs`, `--accept-new-host-keys`, or `.env` disables.

### Logging and exit

- Append one concise entry per quick change to `.opencode/quick-changes.md` using the documented format (date, summary, files, targeted verification command run, deploy mode, deferred checks) so the next `/full` sweep covers everything that was deferred.
- End concisely with what changed, the bare-minimum check/test result, the deploy result (if a deploy was requested), and the deferred checks. Do not narrate skipped checks.

FULL mode resumes when the user says "full mode", "do the full checks", or runs `/full`; a new session without one of the QUICK triggers is also FULL.
