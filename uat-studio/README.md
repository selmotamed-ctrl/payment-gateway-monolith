# Payment Gateway UAT Studio (Standalone SPA + Backend)

A standalone, zero-install Bun 1.4.0 application (`Bun.serve` + `bun:sqlite` + `Bun.sql` + `Bun.build`) providing a complete, **story-driven UAT curriculum**, persistent multi-tester progress tracking, scoped dataset generation & surgical resets, live stack health probing, and **TS ↔ Rust/ntex parity verification** across the entire Payment Gateway Monorepo.

## Quickstart

```bash
cd uat-studio
bun run start
# Opens on http://127.0.0.1:4200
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
| `UAT_PORT` | `4200` | HTTP port for the UAT Studio backend & SPA |
| `UAT_HOST` | `127.0.0.1` | Bind host |
| `UAT_DB_PATH` | `uat-studio/data/uat-studio.sqlite` | SQLite database storing runs, step verdicts, sub-checks, defects, and Data Lab action logs |
| `UAT_SANDBOX_DATABASE_URL` | *(optional)* | Default PostgreSQL 18 Sandbox connection URL for surgical scoped area resets |
| `DATABASE_URL` | *(fallback)* | Fallback PostgreSQL 18 connection URL (guarded by `system_execution_plane` LIVE fence) |

## What It Covers (Zero Stones Unturned)

- **16 Story Acts · 63 Interactive Steps · 442 Granular Sub-Checks** following *Al-Noor Tech* and the internal Operations, Finance, Compliance, Gateway Engineering & Security teams from zero-trust cluster boot to institutional mastery and Rust parity sign-off.
- **33 Workers & Background Loops:** All 28 `core-back` workers, 2 in-process timers (`DedicatedPostgresLogSink`, `PostgresReplicaReadStore`), and 3 `fake-rails-back` background loops (`AutoApprovalScheduler`, `holdSweeper`, `WebhookDispatcher`).
- **137 Portal Routes:** Complete coverage across `admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front`, and `companion-app`.
- **26 Transcripts & CBL Regulatory Schemas:** All 5 released Report/Chrome AI transcripts (`v1.1`), 6 migration prompt fixtures, 8 Gateway AI Spec Importer transcripts, and 7 baseline CBL regulatory schemas (`XML`/`XLSX`/`DOCX`).
- **25 Safeguard Cards (`sg-*`)**, **10 Verified Codebase Bugs (`BUG-01`..`BUG-10`)**, and **13 Rust Parity Deviations & Deferred `501` Groups**.
- **25 Data Lab Actions:** Sandbox API seeders/resets, Fake Rails chaos/account/clearing controls, allowlisted repo CLI seeders & verification gates, and surgical PostgreSQL 18 scoped resets that strictly respect all 11 append-only/no-delete database triggers.

## Features

1. **Dashboard:** Multi-run selector (pre-seeded with both a **TS Stack** run and a **Rust/ntex Stack** run), live 15-service stack health probe, direct portal launch links, 16-Act mastery map, and defects watchlist.
2. **Story Walkthrough:** Split-pane narrative reader with Deep System Learning Briefs, interactive sub-checklists persisted to SQLite, clickable deep links into the target portal routes, inline Data Lab triggers, Verdict & Evidence controls, and `+ Log Defect`.
3. **Data Lab:** Mandatory Dry-Run preview (exact SQL/HTTP/CLI + append-only trigger safety legend), confirmation-phrase guard on destructive resets, and live execution output console + audit log.
4. **Coverage Matrix:** Live search & real-time run pass/fail coverage across every Worker, Route, Transcript, Safeguard Card, Known Bug, and Rust Deviation — every row jumps straight to its covering Story Step.
5. **TS ↔ Rust Parity Comparator & Exports:** Side-by-side step comparison between any two runs, plus Markdown Sign-Off Report, JSON Snapshot Backup/Restore, and formula-injection-safe Defects CSV export.
