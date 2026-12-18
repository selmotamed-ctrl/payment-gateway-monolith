---
id: testing.uat-studio
title: Standalone Story-Driven UAT Studio
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: fake-rails-sandbox-audit-closure-2026-12-17
code:
  - uat-studio/package.json
  - uat-studio/README.md
  - uat-studio/catalog
  - uat-studio/server
  - uat-studio/web
  - uat-studio/test/catalog.test.ts
design_sources:
  - project-design/parts/08-testing/00-strategy.md
  - project-design/parts/08-testing/01-suite-catalog.md
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - design/13-sandbox/fake_rails_and_sandbox_implementation_closure.md
  - design/14-rust-port/10_retiring_typescript_backend.md
tests:
  - uat-studio/test/catalog.test.ts
  - uat-studio/test/server.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
gaps:
  - The provider-redesign and audit-closure UAT truths (17 acts / 70 steps / 489 sub-checks / 145 portal routes; mandatory Fake Rails/Sandbox, 20-family `seed sandbox-providers` with Vault-sealed credentials, dedicated Fake Rails PostgreSQL store, semantic `pgctl sandbox sync` excluding immutable gateways, provider policy/identity/attestation, `PROVIDER_POLICY_VIOLATION`, schema 53, provider-contracts/docs references) are pinned in-process by `uat-studio/test/catalog.test.ts` (10 tests / 6,418 assertions pass); no live-stack UAT run or provider-specific Playwright journey is recorded yet.
  - Live PostgreSQL 18 scoped-reset execution and live stack probes need a running local/staging stack; the tests exercise the HTTP server, SQLite store, dry-run/confirmation guards, run comparator and catalog cross-references in process.
  - The server binds `127.0.0.1` by default and has no authentication; do not expose it beyond a trusted workstation or Codespace port.
  - The Data Lab PG resets are destructive by design and rely on the exact confirmation phrase and the `system_execution_plane` LIVE guard; they are not run in CI.
  - There is no Playwright suite for the UAT SPA; rendering is covered by the server asset tests and manual use.
---

# Standalone Story-Driven UAT Studio

## 1. Purpose

`uat-studio/` is a standalone, zero-install Bun 1.4 application (SPA + backend on port `5299`) for coworkers, QA engineers and platform learners to execute and study the entire Payment Gateway Monolith as one continuous **17-Act Story** ("Al-Noor Tech & Libya's National Payment Gateway: From Zero to Institutional Scale").

It is a walkthrough and evidence tool, not a production service. It does not replace the automated suites; it links every step to the routes, APIs, workers, transcripts, safeguards and invariants that those suites verify.

## 2. Architecture

- **Backend (`uat-studio/server/`):** Bun native primitives only (`Bun.serve`, `bun:sqlite`, `Bun.sql`, `Bun.spawn`), no external runtime dependencies.
  - **Progress store (`db.ts`):** SQLite WAL database (`uat-studio/data/uat-studio.sqlite`) with `uat_runs`, `step_results`, `check_results`, `defects` and `action_logs`. Seeds `run-local-default` (LOCAL full walkthrough) and `run-staging-default` (STAGING release candidate). Legacy stack-profile rows are normalised to `LOCAL`; the valid profiles are `LOCAL`, `STAGING` and `RELEASE`.
  - **Live stack prober (`stackProbe.ts`):** parallel health/portal/mTLS/TCP probes for 15 endpoints: four portals, four edge APIs, Live and Sandbox core, object storage, backup daemon, Maildev, PostgreSQL and Redis.
  - **Data Lab controller (`dataControl.ts`):** 27 allowlisted actions. Enforces dry-run previews, exact confirmation phrases on destructive resets (`400 CONFIRMATION_REQUIRED`), the `system_execution_plane` `LIVE` guard (`403 LIVE_PLANE_GUARD`) and a hard refusal to touch any of the 11 append-only/no-delete tables (`journal_entries`, `journal_lines`, `audit_log`, `audit_chain_anchors`, `operator_case_events`, `gl_shard_repairs`, `storage_objects`, `storage_object_locks`, `storage_object_access_logs`, `report_execution_audit`, `merchant_report_execution_audit`).
  - **Run comparison and reporting (`parityRunner.ts`):** computes per-run coverage, compares a baseline run with a candidate run step by step (`MATCH_PASS`, `BOTH_PENDING`, `REGRESSION_IN_B`, `FIXED_IN_B`, `EXPECTED_RUST_501`, `KNOWN_DEVIATION_DIFF`, `MISMATCH`) and exports a Markdown sign-off report, JSON snapshots with import/restore and formula-injection-safe defect CSVs.
- **Frontend SPA (`uat-studio/web/` -> `uat-studio/dist/`):** bundled offline by `Bun.build`, dark/light themes, EN/AR RTL chrome, `Ctrl+K` command palette and five views: Dashboard (including a collapsible **5-Minute Newcomer Orientation** that displays the active run's configured endpoints from Run Settings and explains the 3-layer deployed architecture, mTLS certificate requirement on Core, and SSH + `systemd` discovery), Story Walkthrough (dynamically interpolating `{{adminFront}}`, `{{adminApi}}`, `{{coreLive}}`, `{{serverHost}}`, etc. from the active run's Run Settings across narratives, **Before You Start** prerequisites, plain-English **Terms Explained** glossaries, numbered `howTo` instructions and one-click copyable commands), Data Lab, Coverage Matrix and Compare & Export.
- **API:** `/api/health`, `/api/catalog`, `/api/compare`, `/api/runs` (+ import), run/step/check CRUD, progress, probe, data-action preview/execute/logs, and Markdown/JSON/CSV exports. `/api/catalog` serves the full catalog including the Evolution v2 coverage matrix.

## 3. Curriculum and coverage

| Dimension | Count | Notes |
| :--- | ---: | :--- |
| Story Acts | **17** | Act 17 adds the Evolution v2 surfaces |
| Interactive steps | **70** | Narrative, Before You Start prerequisites, plain-English glossary, learning brief, persona, route, APIs, workers, transcripts, safeguards, data actions and contract status |
| Granular sub-checks | **489** | `UI_BUTTON`, `DIALOG`, `ROUTE`, `API`, `WORKER`, `TRANSCRIPT`, `INVARIANT`, `LINK`, `PARITY` — every check carries concrete numbered `howTo` steps and copyable CLI/mTLS commands where applicable |
| Workers and background loops | **33** | `pg-workers` families, core in-process event/replica stores and Fake Rails loops |
| Portal routes | **145** | admin-front, merchant-front, checkout-front, fake-rails-front and companion-app |
| Transcripts and schemas | **26** | Report/chrome transcripts, migration prompts, gateway AI spec transcripts and CBL baseline schemas |
| Safeguard cards | **Twenty-five** | UI-wired and catalog-only cards distinguished |
| Verified codebase bugs | **10** | `BUG-01`..`BUG-10`, flagged on their covering steps |
| Implementation deviation/501 entries | **10** | Nine accepted behavioural deviations (`DEV-019`, `037`, `046`, `047`, `049`, `050`, `053`, `063`, `076`) and the `SERVER_PDF` 501 boundary |
| Data Lab actions | **27** | 6 CLI seeders, 7 verification gates, 4 Sandbox API, 4 Fake Rails, 6 PG scoped resets |
| Evolution v2 features | **9** | Config Registry v1, Feature Flags, Policies & Regional Calendar, Workers Ops & Metrics, Sandbox Reference Sync, v2 API Tokens, Event Feed, MT940/camt.053 ingestion, Ed25519 JWKS |
| Estimated minutes | **1,385** | Sum of act estimates |

### 3.1 The 17 acts

| Act | Theme |
| :--- | :--- |
| 1 | Cluster boot, mTLS, health and release identity |
| 2 | Staff auth, MFA and authorities |
| 3 | Merchant onboarding and KYB |
| 4 | Rails, gateways, flows and Fake Rails |
| 5 | Links, checkout and the payer journey |
| 6 | Ledger, wallets and double-entry |
| 7 | Approvals, governance and maker-checker |
| 8 | Workers, outbox and reconciliation |
| 9 | Money movement: cash-outs, refunds and adjustments |
| 10 | AML, screening and cases |
| 11 | Reporting and regulatory filing |
| 12 | Backups, restore drills and object storage |
| 13 | Reports, Guide, Academy and the Companion |
| 14 | Deploy, sandbox and operations |
| 15 | Security, headers and the threat model |
| 16 | Regression, sign-off and release |
| 17 | Evolution v2: config, flags, policies, workers ops, sandbox sync, v2 tokens, event feed, statement formats and JWKS |

### 3.2 Evolution v2 coverage

Act 17 has seven steps (`act17-s01`..`act17-s07`). The nine features are served by `/api/catalog` under `coverage.evolution` and rendered in the Coverage Matrix **Evolution v2 Features** tab, with links to their steps and Data Lab actions. Two Evolution actions are exposed in the Lab: `cli-evolution-e2e` (the DB-gated `evolution_e2e` Rust suite) and `cli-pgctl-sandbox-sync` (LIVE -> SANDBOX reference sync; plan by default, confirmation phrase required to execute).

### 3.3 Implementation contract matrix

The catalog labels each step with its implementation status against the accepted contract: `EXACT`, `KNOWN_DEVIATION`, `RUST_501_DEFERRED` or `CLI_GATE`. The Coverage Matrix surfaces the 10 deviation/501 entries with their covering steps. `SERVER_PDF` is the only explicit 501: report execution answers `501 SERVER_PDF_NOT_CONFIGURED`, and the supported renderer is client Paged.js vector PDF. This is a documentation/verification matrix, not a live comparison of two stacks.

## 4. Verification

```bash
cd uat-studio
bun run typecheck
bun test
bun run build
```

`uat-studio/test/catalog.test.ts` validates 17 sequential acts, unique ids, learning briefs, newcomer prerequisites (`beforeYouStart`), plain-English glossaries, numbered `howTo` actions on every sub-check, zero stale dual-stack/TS-comparison copy, zero hardcoded dev-launcher/`.local/`/`localhost` assumptions, valid Run Settings `{{...}}` template tokens, `bash -n` syntax validation on every resolved command against a remote deployed profile, data-action references and zero dangling cross-references across all six coverage matrices (workers, transcripts, safeguards, bugs, deviations, routes, Evolution). `uat-studio/test/server.test.ts` boots `createUatServer` in memory and verifies SPA asset serving, catalog/run/step/bulk-check/check/defect persistence, CSV formula neutralisation, dry-run and confirmation guards, the LIVE-plane guard, Markdown export and JSON backup/restore round-tripping.

The CI `uat-studio` job runs `bun install --frozen-lockfile && bun test && bun run build`.

## 5. Status and gaps

### Implemented

- Full 17-act / 70-step / 489-check / 145-route curriculum with cross-linked coverage matrices, including Fake Rails/Sandbox/provider redesign and schema 53 truths.
- Persistent multi-tester progress, defects and action logs.
- Dry-run/confirmation/append-only guards on 27 data actions.
- Fifteen-service health probe with per-run URLs.
- Run comparison, Markdown sign-off, JSON backup/restore and CSV export.
- Evolution v2 coverage served and rendered.
- Typecheck, 10 tests / 6,418 assertions and production bundle pass (2026-12-17 audit closure).

### Partial

- Live PG resets and live stack probes need a running stack; the automated tests run in-process.
- The SPA has no Playwright suite.
- No live-stack UAT execution / provider-specific browser journey is recorded; external official-provider/attested testing-server certification is `BLOCKED_EXTERNAL`.

### Deferred

- Authenticated/multi-user server deployment beyond a trusted workstation.
- Automated live-stack execution in CI (requires PostgreSQL, Redis and the full Rust stack).

## 6. Source references

### Design and parts

- `project-design/parts/08-testing/00-strategy.md`
- `project-design/parts/08-testing/01-suite-catalog.md`
- `design/14-rust-port/10_retiring_typescript_backend.md`
- `project-design/parts/00-platform/06-rust-ntex-port.md` (backend architecture)

### Code paths

- `uat-studio/catalog/**`
- `uat-studio/server/**`
- `uat-studio/web/**`
- `uat-studio/test/**`

## 7. Change history

- 2026-11-29: initial Story UAT Studio (Acts 1-16 baseline).
- 2026-12-02: Act 17 / Evolution v2 added; counts corrected to 17 acts / 70 steps / 485 checks / 138 routes / 27 actions / 9 Evolution features; LOCAL/STAGING/RELEASE profiles; contract-status and coverage wording corrected.
- 2026-12-08: Rewrote all 17 acts (70 steps, then 485 sub-checks; now 489 after the 2026-12-17 provider update) from scratch for newcomer engineers running against deployed environments configured via Run Settings; added `resolveRunText` live URL interpolation (`{{adminFront}}`, `{{adminApi}}`, `{{coreLive}}`, `{{serverHost}}`, etc.), `beforeYouStart`, `glossary`, `howTo`, and copyable `command` fields using dynamic `systemd` (`systemctl` / `LoadCredential` / `EnvironmentFile` / `journalctl`) discovery with zero hardcoded `.local/` or localhost assumptions, Dashboard 5-Minute Orientation, safe rich-text formatting, and automated zero-hardcoding + `bash -n` tests in `catalog.test.ts`.
- 2026-12-17: Updated acts/checks for provider identity/policy, mandatory Fake Rails/Sandbox, testing-server attestation, `seed sandbox-providers`, provider contracts/docs, non-truncating `pgctl sandbox sync` and Sandbox mirror route validation; total 17 acts / 70 steps / 489 sub-checks; catalog tests updated.
- 2026-12-17 (audit closure): Catalog reflects 20-family Sandbox provider seed with Vault-sealed credentials, dedicated Fake Rails PostgreSQL store, semantic sandbox sync exclusions, strict verification, per-plane vault/backup isolation and schema 53; portal-route coverage 145; `bun run typecheck`, `bun run build` and `bun test` (10 pass, 6,418 assertions) verified; no live-stack browser journey recorded.
