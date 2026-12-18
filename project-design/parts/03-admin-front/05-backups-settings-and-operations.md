---
id: admin-ui.operations
title: Backups Settings and Operations
status: partial
confidence: high
last_verified: 2026-12-18
verified_against: round3-remediation-2026-12-18
code:
  - admin-front/src/pages/system/backups/**
  - admin-front/src/pages/settings/platform/**
  - admin-front/src/pages/settings/platform/components/**
  - admin-front/src/pages/system/jobs-outbox/**
  - admin-front/src/pages/system/jobs-outbox/components/RuntimeWorkersOpsTab.tsx
  - admin-front/src/pages/reconciliation/**
  - admin-front/src/pages/settings/checkout-help/**
  - admin-front/src/layouts/default.tsx
  - admin-front/src/components/builders/model/settingsSchemas.ts
  - admin-front/src/components/builders/model/settingsCatalog.ts
  - admin-front/src/components/builders/model/settingsSearch.ts
  - admin-front/src/components/builders/PlatformSettingTypedEditor.tsx
  - backend-rs/bins/core-rs/src/seed/platform_settings.rs
  - backend-rs/bins/core-rs/src/routes/admin_extras/platform.rs
  - backend-rs/bins/core-rs/src/routes/admin_system/**
  - backend-rs/bins/admin-edge/src/routes.rs
  - docs/developer/platform-settings.md
  - admin-front/src/utils/xlsx/**
  - packages/ui/src/data/PgSummaryExportCard.tsx
  - packages/ui/src/data/PgFormChecklist.tsx
design_sources:
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md
  - design/06-ui/portal_ui_implementation_plan.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - tests/e2e/admin/backups.spec.ts
  - tests/e2e/admin/platform-settings.spec.ts
  - tests/e2e/admin/jobs-outbox.spec.ts
  - tests/unit/platform-settings.test.ts
  - tests/unit/frontend-security-admin.test.ts
  - backend-rs/bins/backup-daemon-rs/tests/**
  - backend-rs/bins/core-rs/tests/**
  - tests/unit/system-finalization.test.ts
gaps:
  - The Sandbox overview copy ("Sandbox and Fake Rails data are deliberately excluded from backup targets") is imprecise for a shared PostgreSQL cluster: logical backup targets exclude the Sandbox database and the dedicated Fake Rails database, but a physical cluster backup includes `payment_gateway_sandbox` and must never be restored into Live. A dedicated backup/reset policy and copy correction are still open.
  - Backup policy edits create an approval request; the backup page does not link straight to that pending approval, so the checker uses the Approvals queue (the subject type is selectable).
  - Platform settings and checkout-support saves are immediate and audited, not maker-checker; high-risk settings rely on a second reviewer out of band.
  - The settings catalog lives in the admin frontend; a core key without a catalog entry appears as Unregistered until catalog, hints and translations are added.
  - Restore has version-conflict checks but no second-person approval.
  - Table XLSX exports remain current-page only; summary exports use the shared CSV-to-XLSX path.
---

# Backups Settings and Operations

## 1. Purpose and scope

This part owns the admin operational pages that are neither the primary merchant/payment queues nor the guide:

- Backups at `/system/backups`, and object-storage operations at `/system/object-storage`.
- Platform settings at `/settings/platform` (five tabs), checkout support at `/settings/checkout-help`.
- Jobs & Outbox at `/system/jobs-outbox`, including Workers & Ops Health and Sandbox reference sync.
- Reconciliation statement sources and MT940/camt.053 preview at `/reconciliation`.
- Operator self-service (change password) and the Academy team view.
- Their shared export/checklist behavior and authority gating.

It does not own the backup daemon, object-storage daemon, PostgreSQL WAL configuration or restore-drill engine; those are in the deploy/core parts. It documents the admin UI and the contracts it calls.

## 2. Design intent

1. **Read is separate from write.** Read authority can inspect health, versions and history; writes require a stronger authority and are hidden from read-only users.
2. **Versioned configuration, not in-place edits.** Settings and checkout support create a new immutable version; the effective version is the highest version whose effective date has passed.
3. **Restore is preview-first.** A backup file is parsed and summarized before anything is written; invalid entries and version conflicts block apply.
4. **Reason and checklist are part of the audit.** Restore and settings edits record operator, reason and checklist keys.
5. **Backup policy is maker-checker.** A policy save creates a pending approval; a different checker executes it through the approvals queue.
6. **Exports are audited where the server supports it.** Summary and certification exports write audit entries and use the shared XLSX pipeline.
7. **Visibility flags are runtime-config controlled.** Checklist panels can be hidden by deploy configuration without changing the action path.
8. **Runtime operations are governed.** Worker controls that affect money paths require a maker-checker approval; reference sync copies configuration, never transactions or PII.

## 3. As-built architecture

### 3.1 Backups (`/system/backups`)

Page: `admin-front/src/pages/system/backups/index.tsx`.

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| Overview | `GET v1/admin/system/backups/overview` | `security:read` or `gateway:read` |
| Trigger backup | `POST v1/admin/system/backups/trigger` | `security:write` |
| Run restore drill | `POST v1/admin/system/backups/drill` | `security:write` |
| Update policy | `PUT v1/admin/system/backups/policy` | `security:write` |

The page renders:

- Metric strip: WAL archive lag vs alert threshold, daemon reachability, healthy storage targets, latest backup status/time, latest drill status.
- Alerts when backups are not configured or the daemon is unreachable.
- WAL archive lag card: lag, current LSN, last archived LSN, lag bytes, alert threshold.
- Daemon status card: engine mode, configured, overall health, generated time.
- Storage target cards: name, kind, health and detail.
- Backup history table (latest 30 from the daemon or local catalog): id, target, kind, engine, status, start/completion, duration, size, error.
- Latest drill card: status, target time, replayed LSN, double-entry drift, balance mismatches, audit broken links, journal line count and the invariant checks (double-entry zero drift, sharded balance parity, audit hash chain, and object storage when the daemon reports it). The UI reads the camelCase `ok` flags before falling back to counters, so a failed check cannot render as Passed.
- Trigger modal: target `all`/`postgres_core`/`audit_db`/`redis`; kind `full`/`delta`.
- Restore drill checklist modal explaining the isolated scratch restore and invariant verification.
- Policy modal: full cron, delta cron, drill cron, full retention days, WAL retention days, alert lag seconds.

Write buttons are hidden without `security:write`; the backend re-checks. A policy update without an `approvalRequestId` returns `202 PENDING_REVIEW`; the page shows the approval id. The checker executes through the general approvals flow (`BACKUP_POLICY` has a dedicated handler) and must differ from the maker. The overview is `no-store`, syncs daemon catalog rows into the local catalog and falls back to the local catalog when the daemon returns nothing.

### 3.2 Platform settings (`/settings/platform`)

Page: `admin-front/src/pages/settings/platform/index.tsx`.
Catalog: `admin-front/src/components/builders/model/settingsCatalog.ts`.
Search/version model: `settingsSearch.ts`. Typed definitions: `settingsSchemas.ts`.
Seed: `backend-rs/bins/core-rs/src/seed/platform_settings.rs`.

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| List settings | `GET v1/admin/settings` | `settings:read` |
| Summary / export | `GET v1/admin/settings/summary`, `/summary/export` | `settings:read` |
| Backup export | `GET v1/admin/settings/export` | `settings:read` |
| Restore preview / apply | `POST v1/admin/settings/restore-preview`, `/restore-apply` | `settings:read` / `settings:write` |
| Save setting | `PUT v1/admin/settings` | `settings:write` |

The page has **five tabs**:

| Tab | Content |
| :--- | :--- |
| **Platform settings** | The searchable settings workspace (below). |
| **Dynamic Configuration** | Schema-driven configuration registry: definitions with business hours and reload mode (`live`/`restart`), a scope preview resolving APPLICATION → MERCHANT → RAIL → GATEWAY → JURISDICTION → PLATFORM, typed/JSON overrides with effective windows, history and version rollback, plus SLA policies, jurisdictions and regulator profiles. Overrides that require approval are submitted as `CONFIG_DEFINITION_OVERRIDE`. |
| **Flags & Policies** | Feature flags (allow/deny lists, time window, deterministic merchant rollout simulator), retry policies, and regional calendar holiday/override entries. Flags that require approval are submitted as `FEATURE_FLAG`; saves create a new version and audit row. |
| **Communication** | Email/SMS/Google readiness, missing fields, last test/delivery, maintenance banner and test-send actions; each card opens the typed setting in the shared detail drawer. |
| **Notification templates** | Versioned merchant/staff notification templates (subject/body, channel eligibility, edit with checklist). |

The **Platform settings** tab is a searchable workspace, not a flat key list:

- **Sections:** All settings, Payments & routing, Merchants & onboarding, Risk & screening, Reporting & compliance, Governance & approvals, Operations & data, Checkout & support, Advanced & unregistered.
- **Search** matches title, key, section, summary, description, reader, effect, field labels, field hints, option hints, keywords, current value and Arabic text. Multi-word search is AND; the result count is announced.
- **Status filters:** All, Live policies, Decision records, Using defaults, Needs attention.
- **Rows** show the human title, technical key, lifecycle/status badge, risk, effective version, scheduled marker, summary, a one-line value preview and the effect. A content note may add a short paragraph (for example the merchant-report policy).
- **Detail drawer** tabs: Overview (description, reader, effect, risk reason, default, related settings, Guide link, governance warning), Value (typed editor grouped by field with hints, units, option hints and a field filter) and History (current/scheduled/superseded versions, diff, load into editor).
- **Deep links:** `?section=risk&open=screening.fail_closed`; the tab itself is `?tab=config-v1|flags-policies|communication|templates`.
- **New setting** lists known runtime settings with no stored row plus an advanced custom-key path; a custom key is stored but not read until a core reader and catalog entry exist.

Lifecycle semantics:

| Status | Meaning |
| :--- | :--- |
| **Live policy** (`RUNTIME`) | Core reads the key at runtime. |
| **Legacy fallback** (`FALLBACK`) | Read only when the canonical key is absent. |
| **Recorded decision** (`DECISION`) | Decision-register record; no runtime effect. |
| **Retired** (`DEPRECATED`) | No longer read; read-only. |
| **Managed elsewhere** (`MANAGED`) | Another screen owns it; the drawer links there. |
| **System-managed** (`SYSTEM`) | Seeder/deploy owns it; read-only. |
| **Gateway evidence** (`DYNAMIC`) | `gateway.go_live.*` family created by the wizard. |
| **Using default** (`UNCONFIGURED`) | Known runtime key with no stored row; defaults are shown. |
| **Unregistered** (`UNREGISTERED`) | Key is not in the catalog; the screen warns instead of guessing. |

The UI distinguishes **latest** (highest version), **effective** (highest version whose `effectiveFrom` has passed) and **scheduled** (future-effective) versions. The row shows the effective value; a scheduled version is flagged and the drawer warns that saving now supersedes it. The editor is prefilled from the latest version so a scheduled value is not silently replaced.

A save validates the key (`^[A-Za-z0-9._:-]{2,120}$`), requires a JSON object and typed field checks, requires the setting checklist when visible and a change note of at least three characters, then calls `PUT v1/admin/settings` with `{ settings: { [key]: value }, checklist, reason }`. Core writes the next immutable version, audits `PLATFORM_SETTINGS_UPDATED` with settings/checklist/reason, and invalidates the merchant-report and route-health policy caches.

Platform settings are **not maker-checker**: the page does not show a false "Four-Eyes Required" badge; it states that the change is immediate and audited and recommends a second reviewer for high-risk settings. `checkout.support_config` is **Managed elsewhere** and links to `/settings/checkout-help`.

### 3.3 Checkout support (`/settings/checkout-help`)

Page: `admin-front/src/pages/settings/checkout-help/index.tsx`.

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| Current config | `GET v1/admin/settings/checkout-support` | `settings:read` |
| Version history | `GET v1/admin/settings/checkout-support/history` | `settings:read` |
| Summary / export | `GET v1/admin/settings/checkout-support/{summary,summary/export}` | `settings:read` |
| Save config | `PUT v1/admin/settings/checkout-support` | `settings:write` |

The form edits the `checkout.support_config` platform setting: `enabled`, `show_platform_contact`, `show_merchant_contact`, support phone/WhatsApp/email, working hours in Arabic and English, and a bilingual FAQ list.

Validation: email shape when present; 6–15 digits for phone/WhatsApp; at least one Arabic/English question and answer per FAQ. The checklist keys are `SUPPORT_CHANNELS_VERIFIED`, `FAQ_CONTENT_REVIEWED`, `WORKING_HOURS_VERIFIED`, `PAYER_VISIBILITY_REVIEWED`. The page warns on unsaved changes and registers `beforeunload`. A save creates the next immutable version, writes `CHECKOUT_SUPPORT_UPDATED` (before/after) and `CHECKOUT_SUPPORT_EDIT_CHECKLIST`. Version history compares flattened JSON and can load a version into the editor (saving creates a new version).

The live preview shows working hours, the platform contact block, the merchant-contact explanation and FAQ entries; it does not simulate the payer drawer. See `05-checkout-front/01-help-center.md` for the actual payer behavior.

### 3.4 Jobs & Outbox (`/system/jobs-outbox`)

The page has tabs for **Transactional outbox**, **Audit outbox**, **Background jobs**, **Notifications** and **Workers & Ops Health**. Outbox/audit rows are monitor-only (no retry exists); background jobs can be requeued; failed notifications can be retried. The metric strip shows ledger automation state: shards behind their checkpoint (with the most pending lines), shards failing the checkpoint proof, and the last shard scaling.

**Workers & Ops Health** (`RuntimeWorkersOpsTab.tsx`):

- KPI strip across active/failing workers, outbox pending, jobs queued/failed, inbound pending and replica/certificate health.
- Runtime worker table: name, enabled/paused, **money critical** badge, interval, batch size, concurrency, dry-run and `pausedUntil`. The control drawer edits those values; disabling or pausing a money-critical worker must be submitted as a maker-checker approval (`proposeApproval: true`, otherwise `WORKER_APPROVAL_REQUIRED`). The approval subject is `WORKER_CONTROL`.
- **Sandbox reference sync**: dry-run or execute a copy of allow-listed reference tables from Live to the Sandbox plane (catalog, policies, definitions; never transactional or PII tables), with the allow-list shown and the sync audit list below.

### 3.5 Reconciliation (`/reconciliation`)

In addition to run monitoring and variance resolution, the page creates and edits **statement sources** with format (`CSV`, `JSON`, `MT940`, `camt.053`; XLSX is rejected with `XLSX_PARSER_UNAVAILABLE` and is not offered in the parser builder/wizard), parser metadata and the source checklist (`PARSER_CONFIG_REVIEWED`, `SCHEDULE_LAG_VERIFIED`, `DEDUPE_TEMPLATE_REVIEWED`, `SOURCE_IMPACT_REVIEWED`; the source `type` is required by the strict edge schema). For MT940 and camt.053 it renders a client-side parser preview of `:61:` lines and ISO 20022 `<Ntry>` records before upload. Uploads use the upload checklist (`SOURCE_VERIFIED`, `FILE_REVIEWED`, `PERIOD_VERIFIED`, `DUPLICATE_CHECK_ACKNOWLEDGED`), send the statement currency and `autoPost`, and show the detected statement currency. See `01-route-and-page-catalog.md` and the core storage/reconciliation parts for the server pipeline.

### 3.6 Object & Asset Storage (`/system/object-storage`)

The vault console uses the shared page, metric strip, segmented tabs, table and drawer primitives. It has four tabs: cluster/daemon health with maintenance jobs (GC, scrub, AV scan, KEK rewrap) and the JSON result in the shared code block; the object explorer with active locks; the quarantine/AV queue; and the access audit trail. The page-header end slot carries object, quarantine and legal-hold summary badges.

Authority-gated actions: `system:storage:read` (view), `system:storage:admin` (maintenance/rewrap/GC/scrub/AV scan) and `system:storage:legal-hold` (place/lift a hold with a written reason; lifting needs a second checker). Object, quarantine and access tables are server-paged and filtered. The storage engine itself is `parts/01-core-back/13-object-storage.md`.

### 3.7 Operator self-service: change password

The account menu exposes **Change password** on every authenticated admin page. The dialog asks for the current password and a new one (minimum 12 characters, confirmation must match) and calls `POST v1/admin/auth/change-password` (`urlsMap.authChangePassword`). Success signs out the operator's other sessions and asks them to sign in again. The control is available to every signed-in operator; the server enforces the current password and policy. Password reset for a forgotten password remains the public email/SMS flow (`/forgot-password` and `/reset-password`).

### 3.8 Academy team view

The Academy is specified in `03-guide-and-academy.md` §7. Its operational surface is the `SECURITY_ADMIN` team view and the per-user progress calls: `GET/PUT v1/admin/academy/progress`, exam eligibility/start/submit, `GET v1/admin/academy/team`, `GET v1/admin/academy/team/export`, certificate verification and revoke. The page filters by role/status/search; the server XLSX export is audited (`ACADEMY_TEAM_EXPORTED`), and the in-table CSV remains client-side and formula-injection guarded.

### 3.9 Exports and checklist behavior

- Summary metric rows are converted with `downloadXlsxFromCsvLines`; table exports use `useTableXlsx` and cover the rendered page.
- The summary export card disables its button until the checklist is complete.
- `ADMIN_SHOW_CHECKLISTS=false` hides the checklist and treats completeness as true; the action path is unchanged.
- Export endpoints generally audit the checklist keys.
- Deploy writes both build-time Vite values and `runtime-config.js`; runtime wins. `ADMIN_SHOW_HELP_PANELS` controls inline KYB/approvals/merchants help panels, not these exports.

### 3.10 Authority summary

| Surface | UI route gate | Backend read | Backend write |
| :--- | :--- | :--- | :--- |
| Backups | `security:read` or `gateway:read` | `security:read`/`gateway:read` | `security:write` |
| Object & Asset Storage | `system:storage:read`/`admin`/`legal-hold` | same | same |
| Platform settings | `settings:read`/`settings:write`/`security:*` | `settings:read` | `settings:write` |
| Checkout help | `settings:read`/`settings:write`/`gateways.edit`/`security:write` | `settings:read` | `settings:write` |
| Jobs & Outbox | `security:read` | `security:read` | `security:write` |
| Reconciliation | `reconciliation.run`/`resolve` | same | same |
| Academy pages | none (Team: role `SECURITY_ADMIN`) | self: authenticated; team: `SECURITY_ADMIN` | self: authenticated |
| Approvals | `approvals.approve`/`reject` | approval authority | `approval:check` and checker separation |

The UI hides write controls where it knows the authority; the backend remains authoritative.

## 4. Contracts and invariants

1. **Platform settings are append-only versions.** A save never mutates a row; the next version is latest + 1.
2. **The effective version is the highest version whose effective date has passed.** Scheduled versions are never displayed as current.
3. **The catalog is the explanation.** Every seeded/runtime key has a section, summary, description, reader, effect, risk, defaults and field hints; unknown keys are Unregistered.
4. **Restore previews first.** Apply needs explicit confirmation, a reason, the checklist and matching `expectedCurrentVersion`.
5. **Invalid restore entries block apply.**
6. **Backup policy is maker-checker; trigger and drill are immediate writes.**
7. **Platform settings and checkout support are immediate and audited, not maker-checker.**
8. **Money-critical worker changes are maker-checker; reference sync copies configuration only.**
9. **The Academy team view requires `SECURITY_ADMIN` and is audited.**
10. **All spreadsheet exports use the shared XLSX pipeline.**
11. **Runtime visibility flags override build-time flags.**

## 5. Surface

| Surface | Location |
| :--- | :--- |
| Backup page | `admin-front/src/pages/system/backups/index.tsx` |
| Platform settings page | `admin-front/src/pages/settings/platform/**` |
| Jobs & Outbox page | `admin-front/src/pages/system/jobs-outbox/**` |
| Reconciliation page | `admin-front/src/pages/reconciliation/index.tsx` |
| Checkout help page | `admin-front/src/pages/settings/checkout-help/index.tsx` |
| Settings seed/handlers | `backend-rs/bins/core-rs/src/seed/platform_settings.rs`, `.../routes/admin_extras/platform.rs` |
| Backup/object endpoints | `backend-rs/bins/core-rs/src/routes/admin_system/**`, `backend-rs/bins/admin-edge/src/routes.rs` |
| URL map | `admin-front/src/constants/urlsMap/index.ts` |
| XLSX pipeline | `admin-front/src/utils/xlsx/**` |
| Deploy flags | `ADMIN_SHOW_CHECKLISTS`, `ADMIN_SHOW_HELP_PANELS` |

## 6. Operational usage

- **Review backups:** start with WAL lag, daemon reachability, target health and the latest drill. A failed/absent drill is not a healthy backup posture.
- **Trigger a backup:** choose a target and kind; `delta` is not a substitute for a full restore point.
- **Change backup policy:** submit, then have a different checker execute the pending approval from Approvals.
- **Change a platform setting:** search, open the row, read reader/effect/risk and hints, complete the checklist, write a change note and save. Verify current vs scheduled. The change is immediate and audited; ask a second person to review high-risk settings.
- **Change dynamic configuration or a flag:** use the dedicated tab, resolve the scope/rollout first, then save; a value that needs approval returns an approval id.
- **Pause a worker:** propose the change with a reason; a money-critical worker needs a checker.
- **Restore settings:** preview, inspect invalid/missing/version conflicts, then apply with a real reason. Re-preview after a version conflict.
- **Change checkout support:** validate contact channels and bilingual FAQ content, preview, save; payer-visible help changes on the next link fetch.
- **Change your password:** account menu → Change password; other sessions are signed out.

## 7. Status and deviations

Implemented: backup health/lag/targets/history/drill/trigger/drill/policy, backup-policy maker-checker, platform settings search/version/diff/restore/export, five settings tabs including Evolution config/flags/communication/templates, checkout support versioning/preview/diff, Jobs & Outbox monitors, Workers & Ops Health, sandbox reference sync, reconciliation source metadata and MT940/camt.053 preview, change password, Academy team view and shared XLSX/checklist behavior.

Partial: the backup page does not deep-link the pending policy approval; platform settings/checkout support are audited but not maker-checker; the catalog is frontend metadata; checkout support is read-only in the settings workspace; Academy labs are browser-graded; table exports are page-only.

Missing/deferred: no immutable certificate registry beyond the durable issuance rows and 12-month cycle; no backup catalog browser beyond the latest 30; no restore-from-backup UI (drills only); no cron-syntax preview beyond the five-field check.

## 8. Verification and tests

- `tests/e2e/admin/platform-settings.spec.ts` proves sections, search, status badges, the drawer, current vs scheduled versions, unconfigured/managed settings, the typed save body with change note, the communication tab and the phone layout.
- `tests/unit/platform-settings.test.ts` proves seeded-key catalog coverage, field hints, section/status translation, defaults, effective/scheduled versions, unregistered keys, search (including Arabic) and go-live aspect editors.
- `tests/e2e/admin/backups.spec.ts` mocks the overview and verifies health/schedule/drill state and the trigger payload.
- `tests/e2e/admin/jobs-outbox.spec.ts` covers the `MonitorTable` props contract and the workers/sync panels.
- `backend-rs` backup and admin-system tests cover route authority, trigger/drill/policy behavior and audit entries; the backup-daemon tests cover the engines and drills.
- `tests/unit/system-finalization.test.ts` pins the worker-control, approval-subject and sandbox-sync contracts.

The backup Playwright and backend suites need the live stack or PostgreSQL/Redis; the unit checks do not.

## 9. Source references

### Design

- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` — backup/restore/drill intent.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` — admin operations placement.
- `design/15-system-finalization/00_full_system_finalization_plan.md` — Evolution settings, workers and reconciliation completion.

### Code

- `admin-front/src/pages/system/backups/index.tsx`
- `admin-front/src/pages/settings/platform/**`
- `admin-front/src/pages/system/jobs-outbox/**`
- `admin-front/src/pages/reconciliation/index.tsx`
- `admin-front/src/pages/settings/checkout-help/index.tsx`
- `admin-front/src/components/builders/**`
- `admin-front/src/layouts/default.tsx` (change password)
- `backend-rs/bins/core-rs/src/seed/platform_settings.rs`, `.../routes/admin_extras/platform.rs`, `.../routes/admin_system/**`
- `docs/developer/platform-settings.md`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-02 — Current: five settings tabs (platform/config/flags/communication/templates), Workers & Ops Health and sandbox sync, MT940/camt.053 reconciliation, change password, object-storage check on drills.
- 2026-12-01 — Evolution configuration and flags/policies tabs, runtime workers ops.
- 2026-11-26 — Communication tab and encrypted settings secrets.
- 2026-11-03 — Initial canonical operations part.

- 2026-12-17: Documentation audit; backup/reset copy remains imprecise for shared-cluster physical backups. Provider identity changes in Platform Settings/gateway pages are covered in the UI/route parts.
