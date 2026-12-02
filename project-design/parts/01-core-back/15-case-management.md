---
id: core.case-management
title: Type-Aware Operator Case Management
status: partial
confidence: high
last_verified: 2026-12-02
verified_against: final-audit-2026-12-02
code:
  - backend-rs/bins/core-rs/src/routes/admin_operations/operator_cases.rs
  - backend-rs/bins/core-rs/src/routes/admin_writes/ops.rs
  - backend-rs/crates/pg-workers/src/cases.rs
  - backend-rs/crates/pg-workers/src/monitor.rs
  - backend-rs/crates/pg-workers/src/monitor_checks.rs
  - backend-rs/crates/pg-gov-exec/src/finance.rs
  - backend-rs/crates/pg-gov-exec/src/common.rs
  - backend-rs/bins/core-rs/src/cli/cases.rs
  - backend-rs/db/migrations/20261116130000_case_management_taxonomy/migration.sql
  - backend-rs/db/migrations/20261124120000_append_only_case_and_storage_guards/migration.sql
  - admin-front/src/pages/operator-cases/**
  - admin-front/src/tables/tableRegistry.ts
design_sources:
  - design/10-fixes/_0001_operator_cases.md
  - design/11-automation/background_automation_and_workers_plan.md
  - design/11-automation/declarative_regulatory_reporting_engine_final_design.md
tests:
  - backend-rs/bins/core-rs/src/routes/admin_operations/operator_cases.rs
  - backend-rs/bins/core-rs/src/routes/admin_writes/ops.rs
  - backend-rs/crates/pg-workers/src/cases.rs
  - backend-rs/crates/pg-gov-exec/src/finance.rs
  - tests/e2e/admin/operator-cases.spec.ts
gaps:
  - Not every specialist source has a dedicated live context presenter yet; the generic case context uses the stored title/summary/details and source link.
  - The synthetic seeder still writes legacy-shaped cases (`kind` plus attempt/reconciliation links, no taxonomy columns); the API classifier displays them and `core-rs cases backfill` classifies them.
  - The case-type/action labels are authored in English; the Arabic catalogue is partial.
---

# Type-Aware Operator Case Management

## 1. Why this exists

An operator case was a row with a seven-value `kind`, an optional attempt/reconciliation link and a free-text `resolutionNotes` field. That was enough for payment attempts, but the platform now opens cases for backups, regulatory returns, route health, credentials, KYB, ledger/checkpoints, statements, audit-chain integrity, cash-outs, disputes, communications and platform workers. All of them were `MANUAL_REVIEW`, all rendered as UUID-heavy payment contexts, and the UI offered payment-attempt resolution choices to every case.

The real taxonomy was already present in the producer `subjectKey` namespace (`platform.backup:*`, `report.overdue:*`, `route.health:*`, `ledger.shard:*`, …). It is now a first-class case type with a human title, summary, subject, source and timeline.

## 2. Taxonomy and model

`OperatorCase` keeps `kind` as the compatibility queue bucket and adds:

- `case_number` and the derived `CASE-<year>-<5 digits>` reference.
- `case_type` (stable catalog code), `source`, `domain`, `confidentiality`.
- `title_key`, `title_params`, `title_text`, `summary`, `details_json`.
- `subject_type`, `subject_id`, `subject_label`.
- `resolution_code`, `resolution_summary`, `resolved_at`, `resolved_by_user_id`.

Two append-only tables preserve the narrative:

- `operator_case_events` — opened, acknowledged, state/assignment, SLA, source cleared, retripped, resolution proposed/resolved.
- `operator_case_links` — additional related records.

The code catalog is `bins/core-rs/src/routes/admin_operations/operator_cases.rs::catalog_definitions`; it exposes **67 case types** with allowed actions and resolution codes at `GET /internal/admin/operator-cases/catalog`. The catalog decides the source, domain, confidentiality, default priority/SLA, subject type and allowed actions. `kind` is never used as the case identity. Unknown rows fall back to `LEGACY_UNCLASSIFIED`.

The worker-side mapping from a subject key to a type is `pg-workers::cases::case_type_for_subject`. It covers the platform monitor (`platform.backup:*`, `platform.object-storage:*`, `platform.credential:*`, `platform.communication:*`, `platform.worker:*`), report, route, statement, ledger/shard, audit-anchor, outbox, reconciliation, refund-inquiry, deadline, KYB and AML families.

## 3. Creation and lifecycle

`pg-workers::cases` provides the shared metadata/event helpers and `clear_keyed_case`.

- `open_keyed_operator_case`, the platform monitor sink, ledger alerts and governance cases populate the new metadata.
- `clear_keyed_case` sets `RESOLVED`, records `SOURCE_CLEARED` and an event; it does not leave a `[CLEARED]` marker on an OPEN case. A recurrence opens a new case.
- Platform-monitor, route-health, statement-arrival, report-submission and object-storage paths use the system-clear behaviour. A manual `CLOSE_CASE` closes only the case; it does not fix the source.
- Resolution overwrites the final `resolution_notes`, but the original finding remains in `summary`, `details_json` and the `OPENED` event.
- `operator_case_events` and `operator_case_links` have append-only row guards and TRUNCATE guards (migration `20261124120000`); test cleanup uses the two-key maintenance bypass.

## 4. Actions and approval

The server exposes case-type-aware actions:

- Payment-attempt types: `INQUIRE`, `MARK_SUCCEEDED`, `MARK_FAILED`, `CLOSE_CASE` (terminal attempt only) and `ACKNOWLEDGE`.
- Reconciliation/operations/ledger types: `ACKNOWLEDGE`, `OPEN_SOURCE`, `CLOSE_CASE` with a resolution code.
- Resolution codes: `FIXED_AT_SOURCE`, `FALSE_POSITIVE`, `DUPLICATE`, `ACCEPTED_RISK`, `REFERRED`, `NO_ACTION_REQUIRED`, `SOURCE_CLEARED`, `OTHER`; a reference/evidence field is required where the type asks for one.
- No operational type receives provider-reference, settled-amount or attempt-success controls.
- `POST /operator-cases/:id/acknowledge` is single-actor triage (OPEN → IN_PROGRESS) with an event and audit.
- `POST /operator-cases/:id/resolve` validates the action against the case type. `CLOSE_CASE` for a non-payment case requires a resolution code. Resolution is maker-checker: it creates an `OPERATOR_CASE` approval and `pg-gov-exec::finance` executes the attempt/ledger effect with the domain checker role and maker ≠ checker. Provider-reference and settled-amount fields are only read for `MARK_SUCCEEDED`.

## 5. API and UI

The mounted admin read routes are in `admin_operations/operator_cases.rs`; the write routes (`acknowledge`, `resolve`, `PATCH`, bulk actions) are in `admin_writes/ops.rs`:

| Method | Path | Purpose |
| :--- | :--- | :--- |
| GET | `/operator-cases` | List with search, state, kind, case type, priority, assignee and SLA filters; hides `confidentiality=AML` without confidential AML access |
| GET | `/operator-cases/export`, `/summary`, `/summary/export` | Export and metrics |
| GET | `/operator-cases/catalog` | Types, actions and resolution codes |
| GET | `/operator-cases/:id` | Detail with events, links, inquiry schedules and audit trail; refuses AML without access (`403 CASE_CONFIDENTIAL`) |
| PATCH | `/operator-cases/:id` | Assignment/state/priority |
| POST | `/operator-cases/:id/acknowledge` | Triage |
| POST | `/operator-cases/:id/resolve` | Type-aware resolution (approval) |
| POST | `/operator-cases/bulk-inquire`, `/bulk-assign`, `/bulk-state` | Bulk actions |

- The list returns `caseReference`, `caseType`, `title`, `summary`, `subjectType/id/label`, `domain`, `source`, `confidentiality`, `availableActions` and the flattened payment/reconciliation context. The UI no longer treats `attempt` as mandatory.
- Admin list: a human reference/title/type/context column, priority, state, SLA, assignee and actions. The primary action is **Open**; **Inquire** is an overflow action only for attempt cases. Raw payment/attempt/slot/reconciliation columns were removed from the default table; the type filter is catalog-driven.
- Admin detail: **Case context** from the title/summary/subject/details, a type-specific source link, the type-aware narrative and case timeline. Merchant/payment/route cards render only for an attempt; reconciliation cards only for a reconciliation item. Technical identifiers are collapsed under **Technical identifiers**. The resolution modal shows provider/settled fields only for `MARK_SUCCEEDED`; operational cases show the resolution outcome and evidence reference.
- Checkers receive `case:read`/`operator:read` in the seeded FINANCE/COMPLIANCE/MLRO roles, so the Approvals “Open subject” link can reach the evidence. `BACKUP_POLICY`, `STORAGE_LEGAL_HOLD` and `OPERATOR_CASE` approvals resolve their subject context without an attempt.

## 6. Migration and backfill

Migration `20261116130000_case_management_taxonomy` (schema 41, inside the current 48) adds the columns and the two tables. `core-rs cases backfill` classifies existing rows, creates the initial event/link and repairs the initial summary from the historical monitor/report evidence where available. The pre-migration dump is taken by the deploy engine. The migration is forward-only.

## 7. Integration with the finalization work

- The communication readiness check (`COMMUNICATION_UNCONFIGURED`, group `PLATFORM`, domain `OPERATIONS`, source `PLATFORM_MONITOR`, subject `COMMUNICATION_CHANNEL`, auto-clear) raises the keyed case `platform.communication:email` while email is not configured; it clears when the condition disappears. The admin screen maps it to Platform Settings → Communication, and authorised staff are notified in-app and by SMS when configured.
- The gateway wire log and reconciliation finalization work add `RECON_*` and payment cases through the same sink; no new case table is created.
- The object-storage monitor, route health, backup monitor, audit anchor, credential verifier and worker monitor all open keyed cases with the metadata above; the platform monitor is the common `PLATFORM_MONITOR` source.

## 8. Tests and open scope

The catalog test covers classification, attempt-only actions, backup/regulatory readability and references; worker tests cover source-clear and recurrence; the admin Playwright suite covers payment and backup cases. Live verification covered the observed backup and PSP-M cases. Specialist live context presenters, some legacy rows and Arabic labels remain partial (see frontmatter gaps).

## 9. Change history

- 2026-11-16 — Type-aware case management introduced (schema 41); catalog, events, links, actions, backfill and admin redesign.
- 2026-11-26 — `COMMUNICATION_UNCONFIGURED` case.
- 2026-11-24 — Append-only row/TRUNCATE guards for case events and links.
- 2026-12-02 — Rewritten for the Rust implementation: 67 types, `pg-workers::cases` mapping, exact admin routes, `OPERATOR_CASE` approval execution and the append-only guards. Retired `core-back/lib/operatorCases` paths.
