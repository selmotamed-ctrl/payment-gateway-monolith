# Payment Gateway UAT Studio (Standalone SPA + Backend)

A standalone, zero-install Bun 1.4.0 application (`Bun.serve` + `bun:sqlite` + `Bun.sql` + `Bun.build`) providing a complete, **story-driven UAT curriculum**, persistent multi-tester progress tracking, scoped dataset generation & surgical resets, live stack health probing, and full **Rust/ntex + Evolution v2 verification** across the entire Payment Gateway Monorepo.

## Quickstart

```bash
cd uat-studio
bun run start
# Opens on http://127.0.0.1:5299
```

Development watch mode:

```bash
cd uat-studio
bun run build
bun run dev
```

Run tests:

```bash
cd uat-studio
bun test
```

## Environment Variables

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `UAT_PORT` | `5299` | HTTP port for the UAT Studio backend & SPA |
| `UAT_HOST` | `127.0.0.1` | Bind host |
| `UAT_DB_PATH` | `uat-studio/data/uat-studio.sqlite` | SQLite database storing runs, step verdicts, sub-checks, defects, and Data Lab action logs |
| `UAT_SANDBOX_DATABASE_URL` | *(optional)* | Default PostgreSQL 18 Sandbox connection URL for surgical scoped area resets |
| `DATABASE_URL` | *(fallback)* | Fallback PostgreSQL 18 connection URL (guarded by `system_execution_plane` LIVE fence) |

## What It Covers (Zero Stones Unturned)

- **17 Story Acts · 70 Interactive Steps · 485 Granular Sub-Checks** following *Al-Noor Tech* and the internal Operations, Finance, Compliance, Gateway Engineering & Security teams from zero-trust cluster boot to institutional mastery and release sign-off. Act 17 adds the Evolution v2 surfaces: Config Registry v1, Feature Flags, Policies & Regional Calendar, Workers Ops, Sandbox Reference Sync, v2 API Tokens, the cursor Event Feed, MT940/camt.053 statement ingestion and Ed25519 JWKS.
- **33 Workers & Background Loops:** All `core-rs` workers (`pg-workers`), in-process event/replica stores, and `fake-rails-rs` background loops (`AutoApprovalScheduler`, `holdSweeper`, `WebhookDispatcher`).
- **138 Portal Routes:** Complete coverage across `admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front`, and `companion-app`.
- **26 Transcripts & CBL Regulatory Schemas:** All 5 released Report/Chrome AI transcripts (`v1.1`), 6 migration prompt fixtures, 8 Gateway AI Spec Importer transcripts, and 7 baseline CBL regulatory schemas (`XML`/`XLSX`/`DOCX`).
- **25 Safeguard Cards (`sg-*`)**, **10 Verified Codebase Bugs (`BUG-01`..`BUG-10`)**, and **10 accepted Rust behavioral notes / 501 boundaries**.
- **27 Data Lab Actions:** Sandbox API seeders/resets, Fake Rails chaos/account/clearing controls, allowlisted repo CLI seeders & verification gates, the Evolution v2 end-to-end suite and `pgctl sandbox sync`, and surgical PostgreSQL 18 scoped resets that strictly respect all 11 append-only/no-delete database triggers.
- **9 Evolution v2 Features:** Each feature is served by `/api/catalog` and rendered in the Coverage Matrix with links to its Act 17 steps and Data Lab actions.

## Evolution v2 Data Lab Actions

The Data Lab exposes two Evolution-specific actions alongside the existing 25:

| Action ID | What it does | Safety |
| :--- | :--- | :--- |
| `cli-evolution-e2e` | Runs the DB-gated `core-rs` `evolution_e2e` suite: JWKS + Config Registry v1 scope resolution/rollback, workers ops, money-critical approvals, flags, policies, sandbox sync, v2 API tokens and the external event feed. | Writes only into the test database (`PG_TEST_DATABASE_URL` / `DATABASE_URL`); prints SKIP when PostgreSQL is unreachable unless `REQUIRE_DB_TESTS=1`. |
| `cli-pgctl-sandbox-sync` | Plans (default) or executes the LIVE → SANDBOX reference-data sync with `pgctl sandbox sync`. The catalogue excludes PII, ledger, journal and audit tables; `--tables` narrows it. | Plan mode is read-only. Execute mode writes reference tables in the SANDBOX database only; LIVE is read, never written. Requires the phrase `SYNC SANDBOX REFERENCE DATA`. |

Both actions appear in Act 17 (steps `act17-s01` through `act17-s07`) and in the Coverage Matrix → Evolution v2 Features tab.

## Features

1. **Dashboard:** Multi-run selector (pre-seeded with a **LOCAL** full walkthrough and a **STAGING** release-candidate run), live 15-service stack health probe, direct portal launch links, 17-Act mastery map, and defects watchlist.
2. **Story Walkthrough:** Split-pane narrative reader with Deep System Learning Briefs, interactive sub-checklists persisted to SQLite, clickable deep links into the target portal routes, inline Data Lab triggers, Verdict & Evidence controls, and `+ Log Defect`.
3. **Data Lab:** Mandatory Dry-Run preview (exact SQL/HTTP/CLI + append-only trigger safety legend), confirmation-phrase guard on destructive resets, Evolution v2 action help, and live execution output console + audit log.
4. **Coverage Matrix:** Live search & real-time run pass/fail coverage across every Worker, Route, Transcript, Safeguard Card, Known Bug, Evolution v2 Feature, and accepted Rust deviation/501 boundary — every row jumps straight to its covering Story Step or Data Lab action.
5. **LOCAL vs STAGING/RELEASE Comparator & Exports:** Side-by-side step comparison between any two runs, plus Markdown Sign-Off Report, JSON Snapshot Backup/Restore, and formula-injection-safe Defects CSV export.
