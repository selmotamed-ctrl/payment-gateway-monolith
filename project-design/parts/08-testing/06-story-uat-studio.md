---
id: testing.uat-studio
title: Standalone Story-Driven UAT Studio
status: implemented
confidence: high
last_verified: 2026-11-29
verified_against: working-tree
code:
  - uat-studio/package.json
  - uat-studio/README.md
  - uat-studio/catalog/**
  - uat-studio/server/**
  - uat-studio/web/**
design_sources:
  - project-design/parts/08-testing/00-strategy.md
  - project-design/parts/08-testing/01-suite-catalog.md
  - project-design/parts/09-future-and-unimplemented/05-rust-ntex-port.md
tests:
  - uat-studio/test/catalog.test.ts
  - uat-studio/test/server.test.ts
gaps:
  - Live PostgreSQL 18 scoped-reset execution and live TS/Rust end-to-end stack probes require a running local/remote stack; automated tests exercise the HTTP server, SQLite store, dry-run/confirmation guards, parity comparator, and catalog cross-references in-process.
---

# Standalone Story-Driven UAT Studio

## 1. Purpose

`uat-studio/` is a standalone, zero-install Bun 1.4.0 application (dedicated SPA + backend server on port `4200`) designed for coworkers, QA engineers, and platform learners to execute and study the entire Payment Gateway Monolith as one continuous **16-Act Story** ("Al-Noor Tech & Libya's National Payment Gateway: From Zero to Institutional Scale") without leaving a single route, button, dialog, API, background worker, transcript, or Rust/ntex parity requirement unturned.

## 2. Architecture

- **Backend (`uat-studio/server/`):** Built purely on Bun 1.4.0 native primitives (`Bun.serve`, `bun:sqlite`, `Bun.sql`, `Bun.spawn`) with zero external npm runtime dependencies.
  - **Progress Store (`db.ts`):** SQLite WAL database (`uat-studio/data/uat-studio.sqlite`) storing `uat_runs`, `step_results`, `check_results`, `defects`, and `action_logs`. Auto-seeds starter runs for both **TS Stack (`run-ts-default`)** and **Rust/ntex Stack (`run-rust-default`)**.
  - **Live Stack Prober (`stackProbe.ts`):** Parallel health/TCP probes across all 15 platform endpoints (edges, frontends, mTLS cores, Fake Rails, Object Storage daemon, Backup daemon, Maildev, PostgreSQL 18, Redis).
  - **Data Lab Controller (`dataControl.ts`):** Implements 25 allowlisted dataset generation, verification-gate, Fake Rails chaos/account, and surgical PostgreSQL 18 scoped-reset actions. Enforces explicit `dryRun` previews, exact confirmation phrases on destructive resets (`400 CONFIRMATION_REQUIRED`), `system_execution_plane` `LIVE` plane guard (`403 LIVE_PLANE_GUARD`), and programmatic refusal to touch any of the 11 append-only/no-delete PostgreSQL tables (`journal_entries`, `journal_lines`, `audit_log`, `audit_chain_anchors`, `operator_case_events`, `gl_shard_repairs`, `storage_objects*`, `report_execution_audit*`, `merchant_report_execution_audit`).
  - **Parity & Reporting Engine (`parityRunner.ts`):** Computes real-time coverage across every matrix, runs step-by-step TS-vs-Rust parity diffs (`MATCH_PASS`, `REGRESSION_IN_B`, `FIXED_IN_B`, `EXPECTED_RUST_501`, `KNOWN_DEVIATION_DIFF`, `MISMATCH`), and exports Markdown Sign-Off Reports, JSON snapshots (with import/restore), and formula-injection-safe Defects CSVs.
- **Frontend SPA (`uat-studio/web/` → `uat-studio/dist/`):** Bundled offline via `Bun.build` (`web/build.ts`) with dark/light themes, EN/AR RTL chrome, `Ctrl+K` Global Command Palette, and 5 interactive views (`Dashboard`, `Story Walkthrough`, `Data Lab`, `Coverage Matrix`, `Parity Diff & Exports`).

## 3. Curriculum & Zero-Stones-Unturned Coverage (`uat-studio/catalog/`)

| Dimension | Count | Notes |
| :--- | ---: | :--- |
| **Story Acts** | **16** | Chronological flow from cluster boot gates through Rust parity sign-off |
| **Interactive UAT Steps** | **63** | Each includes Narrative, Deep System Learning Brief, Persona, Route, APIs, Workers, Transcripts, Safeguards, Data Actions, and Rust Parity classification |
| **Granular Sub-Checks** | **442** | Covering `UI_BUTTON`, `DIALOG`, `ROUTE`, `API`, `WORKER`, `TRANSCRIPT`, `INVARIANT`, `LINK`, and `PARITY` |
| **Workers & Background Loops** | **33** | All 28 `core-back` workers + 2 core in-process timers + 3 `fake-rails-back` loops |
| **Portal Routes** | **137** | `admin-front` (79), `merchant-front` (41), `checkout-front` (4), `fake-rails-front` (7), `companion-app` (6) |
| **Transcripts & Schemas** | **26** | 5 released Report/Chrome transcripts, 6 migration prompts, 8 Gateway AI Spec transcripts, 7 CBL regulatory schemas |
| **Safeguard Cards (`sg-*`)** | **25** | Distinguishes the 20 UI-wired cards from the 5 catalog-only cards |
| **Verified Codebase Bugs** | **10** | `BUG-01` through `BUG-10` explicitly flagged on their covering steps |
| **Rust Parity Items** | **13** | All 9 documented deviations (`DEV-019`..`DEV-076`) + 4 deferred `501` groups |
| **Data Lab Actions** | **25** | Sandbox APIs, Fake Rails presets, allowlisted CLI seeders/gates, and PG18 scoped resets |

## 4. Verification

```bash
cd uat-studio && bun run build && bun test
```

`uat-studio/test/catalog.test.ts` validates all 16 Acts, unique IDs, learning briefs, sub-checks, and zero dangling cross-references across all 6 coverage matrices. `uat-studio/test/server.test.ts` boots `createUatServer` in-memory and verifies SPA asset serving, catalog/run/step/bulk-check/defect persistence, CSV formula neutralisation, dry-run and confirmation guards, TS-vs-Rust parity diffing, Markdown export, and JSON backup/restore round-tripping.
