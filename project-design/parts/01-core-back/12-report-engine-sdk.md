---
id: core.report-engine
title: Dynamic Report Engine SDK and Report Studio Host
status: implemented
confidence: high
last_verified: 2026-12-03
verified_against: final-audit-2026-12-02
code:
  - backend-rs/crates/pg-report-engine/src/**
  - backend-rs/bins/core-rs/src/routes/admin_report_engine/**
  - backend-rs/bins/core-rs/src/routes/report_host.rs
  - backend-rs/bins/core-rs/src/routes/report_host/**
  - backend-rs/bins/core-rs/src/routes/merchant/report_engine.rs
  - backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs
  - backend-rs/bins/core-rs/src/routes/merchant/report_catalog.rs
  - backend-rs/bins/core-rs/src/routes/merchant_evolution.rs
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/bins/merchant-edge/src/**
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/db/schema-snapshot.sql
  - backend-rs/db/migrations/20261110120000_dynamic_report_engine_sdk/migration.sql
  - backend-rs/db/migrations/20261110130000_report_engine_merchant_and_aml/migration.sql
  - backend-rs/db/migrations/20261110190000_merchant_report_engine/migration.sql
  - backend-rs/bins/core-rs/src/seed/**
  - backend-rs/crates/pg-objstore/src/**
  - admin-front/src/pages/reports/**
  - admin-front/src/lib/reportEngineSdk/**
  - merchant-front/src/pages/reports/**
  - merchant-front/src/lib/reportEngineSdk/**
design_sources:
  - design/12-reporting/dynamic_ai_transcript_report_engine_sdk_plan.md
  - design/12-reporting/report_engine_remediation_plan.md
tests:
  - backend-rs/crates/pg-report-engine/**
  - backend-rs/bins/core-rs/tests/report_transcripts.rs
  - backend-rs/bins/core-rs/src/routes/admin_report_engine/tests.rs
  - backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs
  - backend-rs/bins/merchant-edge/tests/**
  - backend-rs/bins/admin-edge/src/http_tests.rs
  - backend-rs/bins/admin-edge/src/contract_tests.rs
  - tests/unit/report-engine-sdk-mirror.test.ts
  - admin-front/src/lib/reportEngineSdk/__tests__/**
  - tests/e2e/admin/report-a4-layout.spec.ts
gaps:
  - `SERVER_PDF` rendering is not implemented; execution requests for it return `501 SERVER_PDF_NOT_CONFIGURED` and the client Paged.js vector path is the supported renderer.
  - Report execution audits record the actor, scope and verification hash in `report_execution_audit`; they are not copied to the dedicated audit database.
  - Merchant tier controls use an in-process concurrency semaphore and a 60 s cache per core node; a strict global cap across multiple core nodes needs a shared semaphore.
  - `REPORT_READONLY_DATABASE_URL` is used for a dedicated read-only pool and can point at a replica, but a live multi-host replica failover has not been exercised.
  - Pre-v36 local-directory asset bundles are not readable by the Rust host; the shared object vault is required for report asset bundles.
---

# Dynamic Report Engine SDK and Report Studio Host

## 1. Purpose and scope

The report engine turns a declarative, AI-authored `ReportDescriptorSpec` into a bilingual, read-only financial report without storing or executing raw SQL. It is split into three layers:

- `backend-rs/crates/pg-report-engine` is a host-agnostic SDK. It knows the DSL, the compilers, the five verification layers, the read-only executor, the AI transcripts, compatibility classification, previews and the HMAC-signed asset URL helpers. It does not depend on `core-rs` route code.
- `core-rs` is the payment-gateway host adapter. `routes/report_host.rs` owns the generated staff catalog, the autocomplete sources, asset storage, chrome resolution and execution; `routes/admin_report_engine/**` and `routes/merchant/{report_engine,report_writes,report_catalog}.rs` expose the admin and merchant surfaces.
- `admin-edge` and `merchant-edge` proxy the surfaces to the portals under `/api/v1/admin/report-engine/*` and `/api/v1/merchant/report-engine/*`.

## 2. DSL and verification

`ReportDescriptorSpec v1.0` contains:

- `inputs`: typed form fields (`string`, `uuid`, `number`, `integer`, `amount_minor`, `boolean`, `date`, `datetime`, `daterange`, `enum`, `multi_enum`, `entity_autocomplete`, `entity_multi_autocomplete`) with presets and a dependent autocomplete source.
- `datasets`: a safe AST (`from_model`, joins, select aliases, where tree, group by, having, window fields, order by, limit). The compiler emits only parameterized `SELECT` statements.
- `transforms`: deterministic post-query operations (`COMPUTE_COLUMN`, `JOIN_DATASETS`, `PIVOT_DATASET`, `COMPARE_WITH_ASSET`).
- `sections`: `KPI_GRID`, `DATA_TABLE`, `CHART`, `VECTOR_DRAW`, `HTML_TEMPLATE`, `IMAGE_BANNER`, `PAGE_BREAK`.
- `i18n.locales`: mandatory `en` and `ar` dictionaries; additional locales are allowed but must cover every referenced key.
- `required_assets`: flat-file image, JSON or CSV assets delivered in a partnered `.zip`.

The verification pipeline (`pg-report-engine::verifier`) is:

1. **Layer 1** — schema, normalisation and bilingual completeness.
2. **Layer 2** — read-only AST safety, mandatory partition filters, merchant isolation, forbidden secret columns, `EXPLAIN` cost and sequential-scan guard.
3. **Layer 3** — automatic authority inference, cross-domain conflict detection and Security Admin override.
4. **Layer 4** — HTML/CSS/SVG sanitizer and `.zip` asset validation (magic bytes, traversal, zip bombs, comparison data).
5. **Layer 5** — read-only dry run with synthesized inputs.

`buildReportRepairPrompt` returns a deterministic Markdown prompt containing the original JSON, every diagnostic path/code and the `aiFixHint`. Layers report `PASSED`, `FAILED` or `SKIPPED`; an earlier failure means a later layer is `SKIPPED`, never `PASSED`.

## 3. Read-only execution line

`pg-report-engine::runtime` + `executor` enforce the following before and during every query:

- `assertPureSelectSql` rejects anything that is not a single `SELECT`/`WITH` statement and blocks `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `COPY`, `CALL`, `DO`, DDL, `pg_sleep` and other unsafe functions.
- The transaction is `BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY`.
- Session settings are `statement_timeout`, `lock_timeout`, `idle_in_transaction_session_timeout`, `work_mem` and UTC.
- Rows are capped by the dataset `limit` and the host `maxRowsPerDataset`.
- The pool is a dedicated read-only pool (`REPORT_READONLY_DATABASE_URL`), not the application pool, with application name `report_engine_readonly_line`; an unavailable read-only URL is `503 REPORT_READONLY_UNAVAILABLE`, not a fallback to the write pool.

The API maps a timeout to `408 REPORT_QUERY_TIMEOUT` and a cancelled/rolled-back query to the standard execution error response. Datasets execute with bounded concurrency (4) on the read-only pool; transforms run after all datasets complete.

## 4. Host catalog and authority metadata

The staff catalog is the generated snapshot `routes/admin_report_engine/admin_report_catalog.json` (institution name, default currency/timezone, models, enums, conflict rules), included at compile time and exposed as `staff_catalog()`. The merchant catalog is `routes/merchant/report_catalog.json`. A model entry carries:

- model/table names, scalar columns keyed by database column name, enums and relations;
- domain (`LEDGER`, `PAYMENTS`, `MERCHANTS`, `COMPLIANCE_AML`, `GATEWAYS`, `SECURITY_AUDIT`, ...);
- natural roles and required authorities;
- merchant-scopable column and application-scope column;
- optimization rules (`journal_lines` and `payment_attempts` require a bounded `created_at`/period; row limits);
- `minorUnitScale: 1000` for the synthetic `amount_minor`/`balance_minor` vocabulary.

`routes/admin_report_engine/autocomplete.rs` exposes ten staff sources: `merchants`, `applications`, `payment_links`, `pos_terminals`, `gateways`, `payment_rails`, `gl_accounts`, `currencies`, `staff_users` and `aml_cases`, each with a required authority and dependent-input support. The merchant line allows only four safe sources scoped to the merchant: `applications`, `currencies`, `payment_links` and `pos_terminals`.

## 5. API surface

### 5.1 Staff routes (29 mounted)

`core-rs` mounts 29 `/internal/admin/report-engine/*` routes, proxied by `admin-edge` under `/api/v1/admin/report-engine/*` with the admin authority guard:

| Method | Path | Purpose |
| :--- | :--- | :--- |
| GET | `/transcript` | AI authoring transcript for report descriptors (`?domains=`, `?models=`, `?brief=`). |
| GET | `/chrome/transcript` | AI authoring transcript for chrome specs. |
| POST | `/specs/verify` | Five verification layers; returns diagnostics and the repair prompt (24 MB parser). |
| POST | `/specs/preview` | Sandboxed preview; `MOCK` (default, no database) or `LIVE` (access-policy checked and audited). |
| POST | `/specs` | Persist a verified draft; optionally publish. |
| GET | `/specs`, `/specs/:id` | Registry/list and detail with compatibility. |
| POST | `/specs/:id/publish`, `/specs/:id/archive` | Lifecycle. |
| POST | `/specs/:id/authority-override` | Security Admin override with justification; requires `security:write`. |
| GET | `/specs/needs-migration`, `/specs/:id/migration-prompt` | Compatibility migration queue and prompt. |
| GET | `/catalog` | Published catalog filtered by the actor's authority policy; `audience`, `page`, `pageSize`, `search`, `sortKey`, `sortDirection`; returns `total`. |
| POST | `/catalog/:code/execute` | Read-only execution; returns datasets, resolved chrome, asset data URLs and verification hash. |
| GET | `/autocomplete/:sourceKey` | Autocomplete provider query. |
| GET/POST | `/chrome`, `/chrome/:id` | Chrome registry (paged/filtered) and create/update. |
| POST | `/chrome/:id/set-default`, `/chrome/:id/archive` | Single published default per type; archive. |
| GET | `/chrome/needs-migration`, `/chrome/:id/migration-prompt` | Chrome compatibility queue and prompt. |
| POST | `/chrome/reconcile-defaults` | Revoke incompatible defaults with an audit summary. |
| GET | `/executions` | Execution audit list. |
| GET | `/merchant-reports`, `/merchant-executions` | Merchant oversight. |
| POST | `/merchant-reports/:merchantId/suspend`, `.../resume` | Per-merchant Studio suspension. |
| GET | `/merchant-reports/:id/migration-prompt` | Merchant migration prompt. |
| GET | `/aml-bypass/pending` | Pending confidential-AML bypass requests. |
| POST | `/aml-bypass/:id/approve`, `/aml-bypass/:id/reject` | Different MLRO/Security Admin decision. |

### 5.2 Merchant routes (21 mounted)

| Method | Path | Purpose |
| :--- | :--- | :--- |
| GET | `/catalog` | Platform templates plus the merchant's own published reports; strips the query AST. |
| POST | `/catalog/:code/execute` | Scoped execution with the merchant identity injected. |
| GET | `/autocomplete/:sourceKey` | Own applications, payment links, POS terminals and currencies. |
| GET | `/studio/transcript`, `/studio/chrome/transcript` | Merchant-only AI transcripts. |
| POST | `/studio/verify`, `/studio/preview` | Five layers plus merchant-tier limits; `MOCK`/`LIVE`. |
| GET/POST | `/studio/specs`, `/studio/specs/:id` | Own versions and detail. |
| POST | `/studio/specs/:id/publish`, `/studio/specs/:id/archive` | Publish/archive (previous version promoted). |
| GET | `/studio/needs-migration`, `/studio/specs/:id/migration-prompt` | Spec migration queue/prompt. |
| GET/POST | `/studio/chrome`, `/studio/chrome/:id` | Merchant chrome registry and write. |
| POST | `/studio/chrome/:id/set-default`, `/studio/chrome/:id/archive` | Merchant chrome default/archive. |
| GET | `/studio/chrome/needs-migration`, `/studio/chrome/:id/migration-prompt` | Chrome migration. |
| GET | `/studio/usage` | Codes, runs, DB time, hourly limits and suspension. |
| POST | `/studio/templates/:code/clone` | Clone a platform template into the merchant registry. |

## 6. Schema (current version 53)

The report engine tables were introduced by migrations 26, 27, 33, 34 and 35 and remain inside the current schema 54 (83 migrations). They are:

- enums `ReportSpecStatus`, `ReportChromeType`, `ReportAudienceScope`, `ReportAuthorityMode`;
- `report_asset_bundles` (bundle SHA-256, storage object, total bytes, file count, manifest, uploader);
- `report_chrome_specs` (code/version, type, status, one global default per type via a partial unique index, supported locales, spec JSON/SHA-256, publisher);
- `report_definition_specs` (code/version, category, audience, status, latest-published flag, supported/default locales, spec JSON/SHA-256, verification report, inferred roles/authorities, conflict status, confidential AML flag, override fields, publisher);
- `report_execution_audit` (spec, code/version, actor, locale, scoped merchant, redacted inputs, row count, duration, node, verification hash, render target, checklist JSON);
- `merchant_report_specs`, `merchant_report_asset_bundles`, `merchant_report_execution_audit` (append-only), `merchant_report_rate_events`, `merchant_report_studio_status`, `merchant_report_chrome_specs`, with unique `(merchant_id, code, version)`, one latest-published row per merchant/code and the tenant-safe composite FK on `(asset_bundle_id, merchant_id)`.

`REQUIRED_SCHEMA_VERSION` is **54** (`schema 54`, 83 migrations). Version 27 added the AML bypass flag, latest-published uniqueness and the append-only execution audit. Version 33 added the merchant authoring line. Versions 34/35 added compatibility provenance and merchant chrome. The seed calls `seedDefaultChromeSpecs` after the admin users exist, so a fresh database has one published bilingual header and footer marked as global defaults.

## 7. Security invariants

- Report SQL is never stored or accepted as raw SQL; only the AST is persisted.
- Every query runs in a read-only transaction on a dedicated pool.
- A merchant-facing report must bind `merchant_id` to the merchant scope input; the API also rejects a merchant actor whose application scope does not match.
- `FORBIDDEN_SECRET` columns (credential ciphertext, password hashes, sealed secrets) are rejected at Layer 2 and never appear in the transcript catalog.
- A Security Admin override requires the `security:write` authority and a non-empty justification; the override is stored on the spec and audited.
- The execution audit stores redacted inputs and a SHA-256 verification hash of the executed datasets.
- A staff `LIVE` preview evaluates the policy inferred from the models the draft queries and writes `REPORT_SPEC_PREVIEW_EXECUTED`; `MOCK` reads no stored data and writes no audit row.
- A merchant session user restricted to some applications cannot execute a report over merchant-wide models (`403 APP_SCOPE_RESTRICTED`) and is narrowed to its applications for `payment_attempts`; the result cache key includes the application scope and the chrome fingerprint.

## 8. Tests

- `backend-rs/crates/pg-report-engine/**` — spec normalisation, limits, canonical hash, decimal transforms, compiler, runtime guard, executor, compatibility, verifier layers, preview, transcripts and assets.
- `backend-rs/bins/core-rs/tests/report_transcripts.rs` — byte-exact transcript snapshots (the released artefacts).
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/tests.rs` — staff route contracts, execute, chrome, migration and the access-policy checks.
- `backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs` (tests) — merchant tier limits, ownership, scope, quotas, publish rules.
- `backend-rs/bins/{admin,merchant}-edge/tests/**` — forwarding and contract translation.
- `tests/unit/report-engine-sdk-mirror.test.ts` — the admin and merchant client mirrors are byte-identical.
- `admin-front/src/lib/reportEngineSdk/__tests__/**` — formatting, RTL vector mirroring, chrome binding, language prompt, paged-media document and client sanitizer.
- `tests/e2e/admin/report-a4-layout.spec.ts` — real client SDK + Paged.js A4 containment in English and Arabic, portrait and landscape.

## 9. Merchant reporting line

The merchant line is physically separate from the staff registry. It has its own tables, its own host catalog (`routes/merchant/report_catalog.json`) and its own transcript. Both merchant catalog builders (`merchant/report_catalog.rs`, `merchant/report_writes.rs`) carry each column's `dbColumnName`, `type`, `enumName` and `minorUnitScale` from that snapshot into `CatalogColumn`. The compiler derives bind types and casts (`$n::uuid`, `::timestamp`, enum casts) and money scaling from them. Before 2026-12-03 they were dropped, so a merchant spec filtering a UUID or timestamp column failed Layer 2 with `uuid = text`. Merchant hosts keep `maxSeqScanCost = 1` (preserving the previous host policy): any sequential scan of a large table (`payment_attempts`, journals, audit, outbox) is refused, including on an empty table.

### 9.1 Merchant host catalog

The merchant host is an explicit allow-list of directly merchant-scoped models only: `merchants`, `applications`, `wallets`, `payment_attempts`, `cashout_requests` and `rm_merchant_daily_stats`. Each model has an explicit column allow-list. Ledger, credentials, audit, AML, users, payment links, POS terminals, disputes, adjustments, reconciliation rows, webhooks and outbox tables are absent. Models without a direct `merchant_id` are not admitted because the engine cannot inject a scope predicate on them.

### 9.2 Engine-injected identity

`compileDatasetQueryToSql` accepts `options.merchantScope`. It rejects any alias whose model is not merchant-scopable, adds `<alias>.<merchant_column> = $merchant` as a top-level AND for the base alias and every joined alias, and selects a hidden `__scope_merchant_id` column. `executeReport` verifies the injected alias set, asserts every returned row equals the principal's merchant, strips the hidden column, and on mismatch invokes the merchant callback before throwing `ReportMerchantScopeViolationError`; the API audits the event and opens a P1 operator case. An aggregated query casts the hidden scope to text (`MAX(<scope>::text)`) because PostgreSQL has no `max(uuid)`; an aggregate row with a null scope (zero matching rows) is skipped rather than raising a false violation.

### 9.3 Limits and abuse controls

Merchant tier limits are re-checked on verify, save and execute: ≤ 6 datasets, ≤ 2 joins, ≤ 20 select fields, ≤ 2 window fields, ≤ 24 sections, ≤ 10,000 rows, a bounded date range ≤ 92 days (the Studio transcript still advertises the older 30-day default), spec ≤ 256 KB, zip ≤ 2 MB, a 5 s statement timeout, a lower EXPLAIN cost cap and no large-table sequential scans. Runtime controls:

- `merchant_reports.policy` Platform Setting (`enabled` runner/Studio switch, `assetsEnabled` asset-bundle switch, read through a 5 s cache and invalidated after settings writes);
- per-merchant Studio suspension;
- 30 verifications/hour (`MERCHANT_REPORT_VERIFY_PER_HOUR`) and 60 executions/hour (`MERCHANT_REPORT_EXECUTE_PER_HOUR`);
- a daily DB-time budget (default 10 minutes, `MERCHANT_REPORT_DAILY_DB_TIME_MS`);
- 50 codes with 20 versions each;
- one running execution per merchant plus a global semaphore (4);
- a 60 s result cache keyed by `(merchant, spec, inputs, application scope, chrome fingerprint)`.

The merchant transcript prints the current asset policy; when assets are disabled, `required_assets` must be empty and `.zip` uploads are rejected.

### 9.4 Merchant chrome and assets

Merchant chrome lives in `merchant_report_chrome_specs` with unique `(merchant_id, code, version)` and one published default per merchant/type. Merchants author/list/verify/publish/archive their own chrome with `report_engine:author`; publishing and default changes additionally require `MERCHANT_ADMIN`. Merchant responses never include platform chrome lists or specs. Merchant-owned reports using `GLOBAL_DEFAULT` resolve the merchant default first, then the platform default. Merchant chrome assets use the merchant asset bundle store, enforce ownership and the asset policy, and render real logos in previews. Chrome/report asset keys must not collide.

Report asset bundles are stored as one encrypted `application/zip` object in the `REPORT_STUDIO_ASSETS` namespace (`report_asset_bundles.storage_object_id`, `REPORT_ASSET_ENTRY` lock); rendering extracts the requested file in memory. A merchant developer download can mint an HMAC-signed `bundleId`/`assetKey`/`expires`/`sig` URL (`pg_report_engine::assets::sign_report_asset_url`) scoped to a bundle the merchant owns; direct report execution still inlines asset data URLs.

## 10. Compatibility versioning and migration

### 10.1 Version axes

- `REPORT_ENGINE_VERSION` (`1.0.0`) is the runtime compatibility gate. A major mismatch makes stored report and chrome specs non-runnable until migrated.
- `REPORT_SPEC_VERSION` (`1.0`) changes only when a stored report schema becomes incompatible.
- `REPORT_TRANSCRIPT_VERSION` (`1.1`) identifies the AI authoring contract; it may change independently.
- `REPORT_CHROME_SPEC_VERSION` (`1.0`) and `REPORT_CHROME_TRANSCRIPT_VERSION` (`1.1`) are the chrome counterparts.
- `report.version` is the per-document version, not a contract version.

The saved engine/spec/transcript versions are stamped on report and chrome rows. Execution audits record the engine/spec versions. Compatibility is derived at read time and never stored as a lifecycle status.

### 10.2 Compatibility states

- `COMPATIBLE`: supported engine major and spec version, and safe parsing succeeds.
- `NEEDS_MIGRATION`: engine major or spec version mismatch, or missing version metadata.
- `INVALID`: claims current versions but malformed JSON or invalid schema.

Classification extracts the declared version before full parsing, so stale specs never throw a raw parse error. Incompatible rows are excluded from catalogs and cannot run. Direct calls return `409 REPORT_NEEDS_MIGRATION`, `422 REPORT_SPEC_INVALID` or the chrome equivalent.

### 10.3 Migration prompts and pages

- `GET /report-engine/specs/needs-migration` lists current staff and merchant report specs needing migration.
- `GET /report-engine/chrome/needs-migration` lists platform chrome needing migration, default state and impacted report counts.
- Staff, admin-merchant and chrome prompt endpoints build a Markdown prompt from the old spec, the current target transcript and the registered migration guide.
- Admin and merchant report migration pages show red rows, copy/download prompt and Studio prefill. Chrome migration is admin-only for platform chrome and merchant-owned for merchant chrome.
- No automatic migration is performed; the migrated JSON is verified and saved as a new version through Studio.

### 10.4 Default chrome lifecycle

- A platform global default is staff-owned. A merchant default is merchant-owned and scoped to that merchant.
- Archiving a default or detecting an incompatible default clears the flag transactionally and records `defaultRevokedAt`/`defaultRevokedReason`. The admin reconciliation endpoint writes an audit summary; a startup reconciliation logs affected defaults and removes them without an operator actor.
- A revoked merchant default falls back to platform chrome; if no compatible platform default exists the report is blocked. No older chrome version is auto-promoted.
- `defaultCurrency`, `merchantTradeName`, `merchantLegalName` and `merchantDisplayName` are server-populated chrome variables; merchant execution resolves identity from the authenticated merchant row, not report inputs.

### 10.5 Transcript versioning for AI agents

When changing the report engine:

1. Classify the change as major/minor/patch for engine, spec and transcript contracts.
2. Bump `REPORT_ENGINE_VERSION` for behavioural compatibility; bump a spec version only for serialized-schema incompatibility.
3. Add a migration guide and prompt for every major transition.
4. Regenerate or add transcript snapshots under a new version label; never overwrite a released snapshot.
5. Update `report-spec-generator/src/base/MANIFEST.json`, `CHANGELOG.md` and the migration prompt library; refresh the eval corpus and record transcript version/hash.
6. Update this part, the admin/merchant report docs, testing catalog and `TRACKER.md`; run the project-design gate.

## 11. Authoring, print and Studio behaviour

### 11.1 Transcript v1.1

`ReportTranscriptBuilder` emits `report-engine-ai-transcript-v1.1.md` with:

- a mandatory self-validation checklist and a diagnostic-code→fix table;
- the exact limits, required fields, identifier regexes and enum vocabularies;
- the joined-column rule and the missing-column rule;
- an explicit COMPUTE_COLUMN contract;
- KPI-tone vs badge-tone vocabularies, `badge_tone_map` and the `{{$t.*}}`/`asset://`-only HTML template rule;
- SVG asset hygiene (no C2PA/foreign namespaces/metadata);
- authoring recipes and a complexity budget;
- no chrome authoring (headers/footers are a separate `kind=CHROME` workflow).

`reportableModels` excludes engine-internal, authentication, queue, backup, gateway-configuration and report-engine storage tables; Layer 2 rejects them with `MODEL_NOT_REPORTABLE`. The transcript supports `?domains=`, `?models=` and `?brief=`.

### 11.2 Additional verifier/compiler rules

- `AGE_DAYS` is a scalar expression usable with `AVG`/`MAX`; direct `AVG`/`SUM` on datetime/string/enum columns is `AGGREGATE_REQUIRES_NUMERIC`.
- `SUM`/`AVG` over `CASE_WHEN_ENUM` casts numeric `THEN` values to `numeric`.
- Report `HTML_TEMPLATE` tokens other than `{{$t.key}}` produce `UNSUPPORTED_TEMPLATE_TOKEN`.
- A large-table sequential scan is an error only when its estimated cost is at/above `globalLimits.maxSeqScanCost` (admin: 25,000).
- `UNKNOWN_COLUMN` hints point at the joined model alias, or at the relation to join.
- Layer 1 field resolution includes window aliases, transform outputs, pivot wildcards and compare outputs.
- ZIP assets are flattened to unique basenames, `./` prefixes are removed, duplicate basenames are rejected, and required-asset lookup is case-insensitive when unique.

### 11.3 Transforms and diagnostics

- COMPARE_WITH_ASSET accepts an optional `output_field`; the output always contains the source fields, the `asset_field` target value, `_asset_matched`, `_has_discrepancy`, `<field>_expected` and `<field>_variance`.
- COMPUTE_COLUMN `right_operand` is optional only for unary `PERCENTAGE_SHARE`; `PERCENT_BPS` is a valid output format.
- Section-field diagnostics list available fields/datasets, add a closest-match suggestion and distinguish unknown datasets from unknown fields.
- ZERO_NATURAL_ROLE_INTERSECTION remains a non-blocking warning; SUGGESTED_ACCESS_CONFLICT is emitted only when `suggested_access` is present.

### 11.4 Mock preview and A4 print

`preview::MockReportBundleBuilder` builds a database-free, deterministic preview from the spec: typed rows per dataset, window fields, the real transform pipeline, placeholder assets and merchant-scoped inputs. `POST /specs/preview` and the merchant `/studio/preview` accept `mode: "MOCK" | "LIVE"` (default `MOCK`); MOCK still runs the five layers but never queries the database, and the client renders hidden sections when asked.

The paged-media stylesheet uses fixed-layout tables, wraps long values, keeps section titles with content, pairs small charts, prints headers on every page, supports page-level named-page orientation and constrains HTML templates, charts, SVGs and images to the page content box. `show_on_first_page=false` removes the first-page chrome. `tests/e2e/admin/report-a4-layout.spec.ts` asserts containment in English and Arabic, portrait and landscape.

### 11.5 Chrome layout

- `.report-chrome` is a flex column with `position: relative`; the template root fills the configured height. The header/footer roots and the accent bars span the full chrome.
- `ReportChromeSpec.chrome.accent_band` supports 2–6 color segments and takes precedence over `border_style`; the legacy single-color `ACCENT_BAND` remains.
- `defaultCurrency` is a chrome binding; execution returns `currency`. `periodSummary` and `generatedAtFormatted` are localized with the report locale.
- The Chrome Studio preview renders a real A4 frame with sample body content and the global default counterpart.

## 12. API error handling

Invalid spec JSON returns `400 INVALID_JSON_SYNTAX`; a schema failure returns `400 SCHEMA_VALIDATION_ERROR` with the issues. Admin execute returns `404 REPORT_NOT_FOUND` only when the code has no versions and `409 REPORT_NOT_PUBLISHED` with the latest status when versions exist but none is the published latest. Chrome save maps duplicate/reference conflicts and asset-storage failures to specific 409/500 codes. The admin portal renders diagnostics through `ReportDiagnosticsPanel`.

## 13. Safeguard checklists

Report execution, saves, publishes, chrome set-default/reconcile-defaults and merchant-report suspension accept an optional `checklist` string array. The report run keys (`REPORT_SCOPE_VERIFIED`, `INPUTS_AND_PERIOD_REVIEWED`, `CONFIDENTIALITY_ACKNOWLEDGED`) are stored in `report_execution_audit.checklist_json`; publish/chrome/reconcile/suspend actions use their own key sets. Core allow-lists the four publish keys (`SPEC_VERIFIED`, `AUTHORITIES_REVIEWED`, `PREVIEW_REVIEWED`, `PUBLISH_AUTHORITY_CONFIRMED`), stores the accepted list in the audit `afterJson`, and never treats it as authorization. The Studio and Chrome publish dialogs and the migration page submit the same keys.

## 14. Security additions

- `PII_MASKED` values are redacted after query execution unless the actor holds `piiUnmaskAuthorities` (default `security:write`).
- Confidential AML reports require MLRO/Compliance access. A Security Admin may request `allowConfidentialAmlBypass`, but it applies only after a different MLRO/Security Admin approves the `REPORT_AML_BYPASS` request.
- Chrome templates, inline chrome, `global_scoped_css` and custom SVG templates are sanitized. `<style>`, external `src`/`href`, `@import`, event handlers and executable URI schemes are rejected.
- The client Paged.js preview runs in a sandboxed same-origin iframe with a strict meta CSP, external same-origin scripts and `postMessage` page counts with render tokens. Printing copies the paginated DOM into a fresh same-origin print window with scripts stripped. Report font URLs are absolute because Paged.js resolves CSS `url()` against `about:srcdoc`.
- Chrome `required_assets` are loaded during execution and during the Chrome preview.

## 15. Performance and authoring compatibility

- Datasets execute with bounded concurrency (4); transforms run after all datasets complete.
- Window functions are evaluated over the full filtered/grouped result, then the dataset `ORDER BY`/`LIMIT` is applied; base columns referenced only by window/order clauses are added to the inner projection.
- The transcript includes the complete report field reference, dataset/query operators, transforms, sections, inputs, assets, merchant-scope rules, suggested access and chrome fields.
- The report schema accepts up to 64 datasets, 64 transforms, 128 sections, 20 inputs, 6 joins per dataset, 40 select fields and 5 window fields.
- Transform `operation` also accepts `kind`; COMPUTE_COLUMN accepts `compute`, `compute_op` or `operator`; `default_value` accepts a literal, a preset object or `{ literal }`; `view_box` accepts `{ width, height }` or an SVG string; `format_hint` supports `INTEGER` and `BAR` shapes.
- Delta formats include `PERCENT_BPS`; KPI cards reserve a title area and bottom-anchor the metric block. KPI `columns` is transcript-guided (2–3, max 3 per A4 row) rather than schema-capped.

## 16. Change history

- 2026-11-09 — Engine SDK and Report Studio introduced.
- 2026-11-10 — Merchant runner, AML bypass, compatibility.
- 2026-11-11 — Transcript v1.1, mock preview, A4 containment, print layout and chrome bands.
- 2026-11-12 — Compatibility versioning, migration pages, merchant chrome.
- 2026-11-23 — Safeguard checklists and certificate verification notes.
- 2026-12-02 — Rewritten for the Rust host: 29 admin + 21 merchant routes, generated staff/merchant catalogs with ten admin autocomplete sources, read-only pool, schema 48, HMAC-signed report asset URLs and the object-vault asset path. Retired the `core-back/lib/reportEngineSdk` and `core-back/engine/reportStudio` paths.
