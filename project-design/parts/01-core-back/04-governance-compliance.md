---
id: core.governance
title: Governance and Compliance
status: implemented
confidence: high
last_verified: 2026-12-19
verified_against: round4-remediation-2026-12-19
code:
  - backend-rs/crates/pg-domain-gov/src/**
  - backend-rs/crates/pg-gov-exec/src/**
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/crates/pg-guard/src/**
  - backend-rs/crates/pg-compliance/src/**
  - backend-rs/crates/pg-office/src/**
  - backend-rs/crates/pg-domain-comms/src/**
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/bins/core-rs/src/routes/admin_writes/**
  - backend-rs/bins/core-rs/src/routes/admin_aml/**
  - backend-rs/bins/core-rs/src/routes/admin_operations/**
  - backend-rs/bins/core-rs/src/routes/admin_system/roles.rs
  - backend-rs/bins/core-rs/src/routes/admin_writes/users.rs
  - backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs
  - backend-rs/bins/admin-edge/src/routes.rs
  - backend-rs/bins/admin-edge/src/schemas.rs
  - backend-rs/bins/admin-edge/src/contract.rs
  - backend-rs/crates/pg-domain-auth/src/admin_authorities.rs
  - backend-rs/crates/pg-gov-exec/src/access_roles.rs
  - backend-rs/crates/pg-gov-exec/src/commerce.rs
  - backend-rs/crates/pg-gov-exec/src/evolution.rs
  - backend-rs/bins/core-rs/src/routes/admin_operations/approval_actions.rs
  - backend-rs/bins/core-rs/src/security/mfa.rs
  - backend-rs/db/migrations/20261210000000_access_roles_and_direct_authorities
  - backend-rs/bins/core-rs/src/routes/merchant/**
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#part-ix-platform-interfaces-onboarding-governance-compliance-program
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#15
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#16
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#17
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#18
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#19
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#20
  - design/10-fixes/_0001_operator_cases.md
  - design/11-automation/declarative_regulatory_reporting_engine_final_design.md
  - design/06-ui/role_and_authority_management_redesign_plan.md
tests:
  - backend-rs/crates/pg-domain-gov/src/**
  - backend-rs/crates/pg-gov-exec/tests/cashout_netting_live.rs
  - backend-rs/crates/pg-guard/tests/golden_screening.rs
  - backend-rs/crates/pg-guard/tests/resolver_contract.rs
  - backend-rs/crates/pg-workers/tests/worker_remediation.rs
  - backend-rs/crates/pg-workers/tests/db_workers.rs
  - backend-rs/bins/core-rs/tests/evolution_e2e.rs
  - backend-rs/bins/core-rs/tests/worker_remediation.rs
gaps:
  - FIU-confirmed XSDs and CBL XLSX workbooks are not in the repository; the seven baseline schemas are `PROVISIONAL` and the filing gate blocks XML/XLSX filing until a schema is promoted to `CONFIRMED`.
  - A merchant-direct AML-held attempt has no platform-held escrow; the AML case is case-only and cannot post a release.
  - The no-tipping-off guard covers templates and notifications; free-text operator notes are not machine-scanned.
  - Some reporting outputs (DOCX narrative, incidents) are generated, but filing adapters remain environment-specific configuration; authorized external filing certification is BLOCKED_EXTERNAL.
  - The reference XLSX statement parser is unavailable by documented decision; strict CSV/MT940/CAMT.053 parsing is implemented and the admin-front parser builder/API now reject XLSX rather than claiming support.
  - Dispute loss default under D7 remains handed to the finance chargeback approval rather than auto-posted; edge limiters use shared Redis windows when configured (bounded local fallback). `crypto_profiles.tolerance_seconds` is persisted (schema 53); Sandbox refunds now reverse commission proportionally and execute the provider refund flow transactionally with cumulative caps/idempotency.
---

# Governance and Compliance

## 1. Purpose and scope

This part owns the four-eyes approval wrapper and executable governance, the authority model, merchant onboarding and KYB, AML screening/rules/cases, disputes and adjustments, cash-outs, regulatory reporting and filing, incidents, operator cases and confidentiality/tipping-off controls.

It does not own the ledger templates (`03-ledger.md`), the rail engine (`02-engine.md`) or the case-management taxonomy details (`15-case-management.md`); it calls those subsystems inside its transactions.

## 2. Design intent (extracted and synthesized from ./design)

The design defines ten staff roles (`GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `OPERATOR`, `COMPLIANCE`, `MLRO`, `SUPPORT`, plus the merchant roles) and a closed authority catalogue. Every sensitive action goes through one `approval_requests` wrapper with maker ≠ checker, an execution handler and an audit trail.

The four-eyes matrix covers adjustments, cash-outs, commission/velocity changes, sensitive merchant/application fields, AML/velocity rules, AML case release/void, regulatory report submission, join-request decisions, merchant suspension/reinstatement, gateway go-live and admin user authority changes. Emergency suspension may execute immediately and be ratified within 24 h; reinstatement is never emergency.

The design also specifies the onboarding state machine, KYB controls, the seven-layer AML program, declarative AML rules, dispute intake with drafted adjustments, regulatory reporting as configuration, operator cases and strict no-tipping-off rules.

## 3. As-built architecture

### 3.1 Authority model

Authentication resolves a principal (session or API token) in `pg-domain-auth`. A staff session carries a role and a non-empty authority list; `require_authorities` is an OR check and `*` satisfies for staff. The merchant catalogue is closed (`17` authorities plus a v2 token scope catalogue of `7`); unknown strings and `*` are rejected for merchants, implications are applied (`merchant:read`/`merchant:write`, `link:write` → `link:read`/`payment:read`, etc.) and the UI projection is derived, not authoritative. The staff catalogue has 58 canonical keys including the four dedicated Sandbox control authorities (`sandbox:read`, `sandbox:write`, `sandbox:secrets`, `sandbox:global_reset`); Sandbox handlers enforce them per route (Fake Rails account secrets and destructive resets are separated from ordinary reads/writes, with wildcard-only escalation) and the gateway/security system roles receive them in the authority baseline.

`actor_from_request` requires a human user, rejects `SYSTEM_AUTOMATION` as a human actor/checker and marks a checker only with `approval:check`. Checker equality compares UUIDs canonically (upper-case/simple/braced forms are the same checker, malformed values mismatch), staff wildcard `*` satisfies the checker authority check, and the approval action/route requires `approval:write` + `approval:check`; the domain checker role is additionally enforced by the executor. The admin routes declare authorities per policy; the edge/UI duplicates are advisory. Executing `USER`, `MERCHANT` or `ACCESS_ROLE` approvals drops the process MFA-required cache, updates shared auth-context snapshots for the Sandbox mirror, advances `users.sessions_invalid_before`/revokes refresh families (and merchant-status USER/MERCHANT changes invalidate every affected staff/merchant user's sessions and refresh families in the same transaction); suspension/closure/reinstatement never removes the revocation cutoff.

AML reads require `has_confidential_aml_access`: role `COMPLIANCE`/`MLRO`, or `aml:read`/`aml:write`. Reporting submit/acknowledge additionally requires `assert_reporting_authority` (MLRO/COMPLIANCE or the reporting authority list). The approval route also enforces the domain checker role, so `approval:check` alone cannot approve an AML case.

### 3.2 Approval lifecycle and execution

`pg-domain-gov` owns the pure lifecycle; the admin route adapter owns the HTTP envelope and the state machine:

- `propose` creates `PENDING_REVIEW` (some producers may start from a draft);
- `approve` requires a pending/approved request, a different checker, a valid base version, an unexpired request and the domain checker role; it executes the subject and sets `APPROVED` or `EXECUTED`;
- `reject` requires a reason and sets `REJECTED`; a withdrawal (maker, or an authorised `approval:write` officer) sets `WITHDRAWN`; an undecided expired request is closed as `EXPIRED`; the withdrawal authority is enforced at core;
- emergency execution records `EMERGENCY_RATIFICATION`, a deadline and a ratifier; the ratifier does not re-run the execution;
- `extend-emergency` extends once with a second officer; unratified emergency actions escalate and lapse per D7.

`pg_gov_exec::execute_approval_subject` runs inside the checker's transaction and enforces:

1. a checker is present;
2. `SYSTEM_AUTOMATION` (by id or by the canonical e-mail) can never be a checker;
3. maker ≠ checker;
4. the subject type is normalized and the domain checker role is allowed;
5. the subject handler runs; unknown subjects answer `409 NO_EXECUTABLE_SUBJECT`.

The subject mutation, the ledger posting where money moves, the audit row and the approval state change commit together. The dispatcher never invents a checker; a queued adjustment uses the checker recorded on the approval.

**27 executable subject types:**

| Family | Subjects |
| :--- | :--- |
| Commerce | `MERCHANT`, `WALLET`, `APPLICATION`, `POS_TERMINAL`, `USER`, `JOIN_REQUEST`, `BENEFICIAL_OWNER`, `COMMISSION_PROFILE`, `VELOCITY_RULE` |
| Finance/ledger | `ADJUSTMENT`, `AML_CASE`, `OPERATOR_CASE`, `GL_SHARD_REPAIR`, `ROUTE_HEALTH_OVERRIDE` |
| Compliance/reporting | `AML_RULE`, `REPORTING_RULE`, `REPORTING_RULE_SCHEMA_BINDING`, `REGULATORY_REPORT`, `REGULATORY_REPORT_SCHEMA`, `FILING_ADAPTER` |
| Storage | `STORAGE_LEGAL_HOLD` |
| Gateway | `GATEWAY_VERSION` |
| Evolution/settings | `WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`, `PLATFORM_SETTING`, `CASHOUT_REQUEST` |

Domain checkers (`DOMAIN_CHECKER_ROLES`): adjustment/wallet/shard repair → `FINANCE`; AML case/rule and regulatory report/filing adapter → `MLRO`; reporting rule/schema → `MLRO` or `COMPLIANCE`; user/gateway → `SECURITY_ADMIN`; merchant/join request → `COMPLIANCE`/`MLRO`/`OPERATOR`; legal hold → `SECURITY_ADMIN`/`COMPLIANCE`; operator case → `FINANCE`/`OPERATOR`/`COMPLIANCE`/`SECURITY_ADMIN`.

Commission/velocity creation is special: `POST /commission-profiles` and `POST /velocity-rules` may carry `proposeApproval: true`. The route pre-allocates the row id and proposes `{kind: CREATE, ...}`; the checker inserts the row stamped with `approval_request_id` and writes the `*_CREATED` audit (`catalog_create.rs`). A replayed approval is idempotent; an id owned by another approval is refused.

### 3.3 Evolution governance

`pg-domain-gov::subject_v2` adds policy-as-data approvals: a `WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`, `PLATFORM_SETTING` or `CASHOUT_REQUEST` approval carries the policy/M-of-N context, field-level detail changes (`diff_json_fields`), and a decision is evaluated with `evaluate_multi_approvals`. The executor (`pg-gov-exec::evolution`) applies the change and audits it; a cash-out approval writes the same `CASHOUT_EXECUTED`/`CASHOUT_REJECTED` vocabulary as the admin process route. The merchant cash-out request creates a `CASHOUT_REQUEST` approval with the cash-out id as `subject_id`, so the staff decision can be a checker rather than the requester.

### 3.4 Detail change log

Admin merchant descriptive edits write `detail_change_logs` directly. Emergency suspension writes status field rows tied to the approval. An approved sensitive merchant patch writes one row per JSON-Patch operation with the checker as actor, the approval id as request id and source `ADMIN`. `DetailChangeService`/`diff_json_fields` implements recursive diffing and optional redaction; coverage is narrower than "every edit" (the actor recorded is the checker, not the maker).

### 3.5 Onboarding and KYB

The join-request state machine is implemented in `admin_writes` and the merchant onboarding routes:

- admin-assisted creation starts in `DRAFT`; submit validates profile/owners/documents, runs onboarding screening, computes the four-eyes decision, refreshes duplicate flags and sets `SUBMITTED`/`IN_REVIEW`/a screening outcome;
- assign moves to `IN_REVIEW`;
- request-info pauses the SLA (`sla_paused_at`, remaining seconds) and sets `INFO_REQUESTED`;
- decide enforces readiness, blocks open confirmed-match cases and either creates a `JOIN_REQUEST` approval or executes inline when four eyes is not required;
- withdraw supersedes a pending approval (`WITHDRAWN`) and records the reason/checklist;
- `JoinRequestExpiryWorker` expires abandoned drafts and overdue reviews, excluding `PENDING_CHECKER` and paused SLAs.

Readiness requires the canonical checklist, required accepted/unexpired documents, active beneficial owners meeting the threshold, owner screening status, a non-blocked screening result and payout details. Duplicate detection compares tax id, registration, phone and e-mail and hashes the payout account, owner national id and document SHA-256. Approval requires every canonical review checklist item; a partial checklist is `409 JOIN_REQUEST_CHECKLIST_INCOMPLETE`.

`join_request.four_eyes_policy` supports `ALWAYS`, `RISK_BASED`, `NEVER`. Risk-based triggers include high risk tier, any screening match, PEP owners, large ownership, high-risk category, previous rejection, duplicate/related flags, payout-owner mismatch and expected volume.

KYB controls implement document expiry, actionable-document rules, duplicate justification, payout-holder comparison, configurable required documents and refresh policy. `KybExpiryWorker` marks expiry, queues 30/7-day notices, suspends after grace and starts periodic revalidations; `KybScanWorker` scans PENDING (and re-scans CLEAN after `KYB_RESCAN_DAYS`) with ClamAV/EICAR, fails closed, quarantines INFECTED and opens a P1 case.

### 3.6 AML program

| Layer | Implementation |
| :--- | :--- |
| L1 onboarding screening | `pg-guard::merchant_screening` on join-request submit; a confirmed sanctions match raises a case and blocks activation; provider error fails closed |
| L2 ongoing screening | `PeriodicScreeningWorker` re-screens active merchants and owners; confirmed match → case + suspend; `FALSE_POSITIVE` suppression supported |
| L3 transaction-time posture | `AttemptGuardPipeline` checks merchant status, velocity, watch-list and AML rules inside attempt creation; a confirmed match or BLOCK creates a terminal blocked attempt |
| L4 transaction monitoring | `AmlMonitoringWorker` runs a daily structuring/anomaly sweep over a lookback window and opens keyed cases; attempts also evaluate rules at initiation |
| L5 case management | `aml_cases` with severity, SLA, reviewer, confidentiality; propose → a different MLRO approves; release/void posts the ledger |
| L6 regulatory reporting | `RegulatoryReportWorker` drafts scheduled returns; evaluator creates DRAFT reports on settlement; schema registry + generator produce validated XML/XLSX/DOCX; filing gate blocks provisional schemas |
| L7 record keeping | Audit rows, rule versions, detail changes and the opt-in retention worker |

The AML rule engine supports `SINGLE_AMOUNT`, `CUMULATIVE_WINDOW`, `STRUCTURING`, `RISK_TIER`, `COUNTERPARTY_COUNTRY`, `RAIL` and `MERCHANT_DIRECT_AMOUNT`, with `HOLD`/`FLAG`/`BLOCK`/`CASE_ONLY`. Severity starts at the rule base and correlates with velocity, tier, volume, open cases, confirmed sanctions and potential PEP. On HOLD the guard records `AML_HOLD_PENDING_CAPTURE`; the escrow is booked only after a verified capture (merchant-direct holds are case-only).

The 24-hour merchant window is read with enum-typed status constants inlined (not a bound text array), so PostgreSQL uses `payment_attempts_aml_merchant_cov_idx` / `payment_attempts_aml_application_cov_idx` as index-only scans. A short per-merchant/application/currency cache (`AML_WINDOW_CACHE_MS`, default 1 s, `0` disables) avoids rerunning the same 24-hour aggregate for every attempt in a burst; the next attempt sees the previous second's additions.

AML case resolution:

- `RELEASE`: requires the verified-capture escrow; posts the release, sets `SUCCEEDED`, clears the hold substatus and commits the slot.
- `REJECT`: posts `AML_VOID` only when an escrow exists; a not-yet-captured hold fails with no posting.
- `ESCALATE`: leaves money in `AML_HOLD`, sets `ESCALATED_STR` and opens a P1 case.
- `HOLD`: freezes the case without moving money.
- `MERCHANT_DIRECT`: never posts.

A confirmed sanctions match in periodic screening auto-drafts an STR (`DRAFT`) through the reporting engine.

**AML detail projection and case-ref search (UAT redesign, 2026-12-23).** The AML case detail selects the pinned hold journal entry with `ref_type::text` (`admin_aml.rs`), avoiding an enum decode failure. The cases list splits `search=AML-<suffix>` (`split_case_ref_search`) and filters by the hyphen-stripped case-id suffix (`push_case_ref_condition`), so the canonical Case B reference `AML-00021565` returns exactly that case and a non-matching suffix returns none; `aml_case_detail_reads_hold_journal_entry_ref_type` and `aml_case_search_by_case_ref_returns_the_case` cover both paths.

### 3.7 Disputes and adjustments

Dispute intake is `POST /admin/disputes`. The route queues an `ADJUSTMENT_EXECUTION`/`DISPUTE_INTAKE` job and answers `202`; the worker transaction:

1. dedupes on `(gateway_id, external_dispute_ref)`;
2. locks the attempt, caps the chargeback to the unrefunded amount;
3. creates the dispute and a `CHARGEBACK` adjustment in `PENDING_REVIEW` plus a `SYSTEM_AUTOMATION` approval;
4. posts the reserve leg for non-`MERCHANT_DIRECT` settlements;
5. writes audit rows.

`ADJUSTMENT` execution supports:

- `REFUND` — three phases (claim, gateway refund, finalize); the claim refuses a non-settled/`AML_HOLD` attempt before the gateway call; the finalizer books the approved reversal, not the engine;
- `CHARGEBACK` — won/lost/insufficient; a non-merchant-direct reserve posts only the reserve→treasury leg on LOST; merchant-direct LOST reverses only commission and WON posts nothing; a LOST above `negativeBalanceCeiling` (posting-currency wallet) is held and opens a case;
- `CORRECTION`/`MANUAL_DEBIT`/`CASHOUT_SUBTRACTION`/`MANUAL_CREDIT` — use their ledger templates; a rejected adjustment releases an existing reserve once and is idempotent.

Refunds are capped to the unrefunded settled amount and idempotent on the adjustment id. The template follows the attempt ownership mode (see `03-ledger.md` §3.3).

### 3.8 Cash-outs

A merchant creates a `CashoutRequest` (PENDING) with a destination snapshot and a `CASHOUT_REQUEST` approval. The admin `POST /cashouts/:id/process` and the approval executor both converge on the same state machine:

- unresolved AML cases in `OPEN`, `IN_REVIEW`, `PENDING_CHECKER`, `FROZEN`, `ESCALATED_STR` block a payout;
- the wallet debit is serialized by the advisory lock and pre-locked shards;
- commission netting may occur before the payout (`net_commission_before_cashout`, `netting_at_cashout_enabled`);
- success posts `CASHOUT` (`Dr MERCHANT_WALLET` / `Cr TREASURY`), writes `CASHOUT_EXECUTED` and sets `COMPLETE`/`SUBTRACTED`;
- rejection writes `CASHOUT_REJECTED` and sets `REJECTED`;
- a replayed payout of a terminal cash-out is an idempotent skip; another terminal state is a conflict.

The reviewer is by construction a different user from the merchant requester.

### 3.9 Regulatory reporting and filing

Reporting is format-aware:

- a canonical encrypted JSON payload plus zero or more outputs: XML validated against a compiled XSD, XLSX generated from a declarative workbook/template, DOCX narrative;
- a `RegulatoryReportSchema` registry and per-(authority, report type, report code, format) default bindings; a rule can pin a schema per format;
- schema lifecycle `DRAFT → PROVISIONAL → PENDING_APPROVAL → CONFIRMED → SUPERSEDED → ARCHIVED`, promoted by a `REGULATORY_REPORT_SCHEMA` approval.

`ReportingRuleEvaluator` evaluates a settled attempt against effective rules and creates DRAFT reports with `reportCode` and `requiredOutputFormats`; `RegulatoryReportWorker` drafts scheduled returns (PSP-M monthly, AML-Q quarterly, AML-A annual, LTR business-day batch) per closed `Africa/Tripoli` period. Aggregates filter `payment_attempts.env = 'LIVE'`, so Sandbox traffic cannot enter a filing.

Output generation:

- XML: compile the uploaded XSD into a safe AST, walk `xs:sequence`, apply mapping/transform, escape values, validate cardinality/types/facets/enums and cross-field assertions;
- XLSX: load an uploaded workbook or generate the declared workbook server-side, fill rows/totals/narrative, guard formula injection, validate required columns/totals/sections;
- encrypt and hash every output (revision, schema version, validation status `NOT_GENERATED`/`PROVISIONAL_SCHEMA`/`VALIDATED`/`INVALID`).

Submission enforces `pg_compliance::gate`: the report must be `APPROVED`, every required output current/`VALIDATED` with a matching payload hash, and the schema `CONFIRMED`. `PROVISIONAL_SCHEMA`/`INVALID`/missing outputs block filing (`REPORT_SCHEMA_NOT_CONFIRMED`). The seven baseline schemas and five baseline return kinds (STR, LTR, PSP-M, AML-Q, AML-A) are provisional because no FIU XSD/CBL workbook is committed.

KYB document detail (`GET /internal/admin/kyb-documents/:id`, `admin_operations/onboarding.rs::kyb_detail`) returns `duplicateMatches`, the same SHA-256 under other merchants (newest 20, with merchant and join-request status). The duplicate counts are derived from that list. It also returns `openRevalidations` (`OPEN` only), `openJoinRequest` (the linked request when open, otherwise the merchant's newest `SUBMITTED`/`IN_REVIEW`/`INFO_REQUESTED`/`PENDING_CHECKER` one), `canRequestReplacement` (an open join request exists) and `canRequestRevalidation` (merchant `ACTIVE`, document not `UPLOADED`, no open join request, no open revalidation). `readiness` is `null` on this route; the join-request detail carries it. The KYB content route decodes `size_bytes` (`INTEGER`) as `int8` and a nullable `join_request_id`.

The baseline schemas and their default bindings are created lazily by `ensure_baseline_reporting_schemas` (`routes/admin_writes/aml.rs`) on the first `GET /aml/report-schemas`, `GET /aml/report-schema-defaults` or output generation. The Reporting Studio issues the two reads in parallel, so seeding runs in one transaction under a PostgreSQL advisory lock, and the schema insert absorbs a conflict on either unique index (`seed_key` or `(authority, schema_code, version)`). Before 2026-12-03 the losing first-use call answered `500`.

External filing adapters are encrypted, maker-checker configured and transport-tested; a filing creates a `PENDING` submission before dispatch, records the authority reference and reconciles the result. Manual filing records the evidence without an adapter.

### 3.10 Incidents and operator cases

Incidents have a state machine, timeline, responders, actions, links and communications; an INC report can be generated. Operator cases are type-aware (see `15-case-management.md`): a payment case can `MARK_SUCCEEDED`/`MARK_FAILED`/`CLOSE_CASE`; an operational case only acknowledges/closes with a resolution code. `POST /operator-cases/:id/resolve` proposes `OPERATOR_CASE`; `acknowledge` is single-actor triage. Source-cleared monitor/route/statement/report cases resolve with a system event; a recurrence opens a new case. Bulk inquiry schedules a `GatewayInquirySchedule` after eligibility checks; the poll worker owns execution.

### 3.11 Confidentiality and tipping-off

`pg-domain-comms::tipping_off` rejects non-`INTERNAL` templates whose subject/body references AML variables, classifies confidential cases and redacts AML-like payload keys for non-INTERNAL classes. The notification worker calls the guard before delivery; a refused template is a delivery failure, not a sent message. `template_store` validates operator templates for empty body, variable allow-list and the same tipping-off rule.

AML reads are gated by `has_confidential_aml_access` on every `/admin/aml/*` route; reporting actions additionally require the reporting authority. Support cannot read confidential AML data.

## 3.x Provider classification and governance (2026-12-17)

Provider classification (`provider_source`/`provider_environment`) is immutable on a gateway and enforced by schema-51 triggers and the shared `pg-provider-policy` matrix; creating a forbidden class is rejected at the core API (`400 PROVIDER_POLICY_VIOLATION`) rather than via an approval, and changing classification requires a new integration row. The testing-server designation is a deployment/signed-attestation control (production refused), not an approval subject. Platform setting/provider-policy questions recorded in the deferred/known-gap list remain unchanged.

### 3.x Session invalidation, maker-checker and flow-guard remediation (2026-12-17)

- Merchant suspension/closure/session/role changes and executed `USER`/`ACCESS_ROLE` approvals revoke refresh token families and advance `sessions_invalid_before` inside the same governance transaction; refresh-token rotation binds an optional device hash (mismatch revokes the family), replay of a rotated token revokes all the user's refresh families and cuts off older access tokens, and `logout all sessions`/password reset revoke older families while preserving the replacement session.
- The route resolver used by `pg-guard`/`pg-gov-exec` is shared (credential policy/owner binding, route health/canary, commission hierarchy with effective windows and currency), with contract tests against the core checkout resolver. Effective-dated settings readers now filter on `effective_from`/`effective_to` in worker and governance paths.
- Approval subject context, one-open-per-record (`approval_requests_one_open_subject_idx`), canonical UUID checker comparison and wildcard checker authority are enforced with tests; `SYSTEM_AUTOMATION` remains unable to check.

## 4. Contracts and invariants

1. Maker and checker are different users; the database enforces this on insert/update and the application re-checks.
2. `SYSTEM_AUTOMATION` can be a maker but never a checker, ratifier or human actor.
3. An approval executes only from a decidable state, unexpired and with a matching base version; otherwise `APPROVAL_NOT_PENDING`/`BASE_VERSION_MISMATCH`. A record can have only one open (`DRAFT`/`PENDING_REVIEW`/`APPROVED`) approval: the partial unique index `approval_requests_one_open_subject_idx` enforces it at the database, `create_approval_on` returns `409 APPROVAL_ALREADY_PENDING`, and successful `USER` execution expires any other open request for the same account. A repeated staff PATCH that proposes the current values is refused as `USER_NO_CHANGES` rather than queued.
4. A rejection requires a reason and never executes.
5. An approved subject executes atomically with its state change and ledger posting where money moves.
6. AML release/void is the only writer for an `AML_HOLD` attempt; expiry/cancel exclude held attempts.
7. A chargeback requires a finance checker; an unknown outcome or a ceiling breach is held, not posted.
8. A refund cannot exceed the unrefunded settled amount and is idempotent on the adjustment id.
9. `PROVISIONAL` reporting schemas can create internal drafts but never file.
10. Non-`INTERNAL` notifications cannot reference AML variables.
11. AML data is restricted to confidential roles at `/aml/*`; support cannot read it.
12. A cash-out is never paid while an AML case is open/reviewing/frozen/escalated.

## 5. Data / API / config / deployment surface

### Schema

- `approval_requests`, `detail_change_logs`, `audit_log`, `operator_cases`, `operator_case_events/links`.
- `join_requests`, `kyb_documents`, `kyb_revalidations`, `beneficial_owners`.
- `aml_screenings`, `aml_screening_matches`, `aml_rules`, `aml_cases`, `aml_case_evidence`.
- `disputes`, `dispute_attachments`, `adjustments`, `cashout_requests`.
- `reporting_rules`, `regulatory_reports`, `regulatory_report_schemas`, `regulatory_report_outputs`, `regulatory_schema_default_bindings`, `regulatory_rule_schema_bindings`, `external_filing_adapters`, `external_submissions`.
- `incidents`, `incident_*`, `platform_settings`, `worker_controls`, `feature_flags`, `config_definition_overrides`.

### Admin routes (representative)

- Approvals: `GET /approvals`, `/summary`, `/export`, `/:id`; `POST /:id/{approve,reject,extend-emergency,withdraw}`.
- Onboarding/KYB: `/join-requests/**`, `/kyb-documents/**`, `/merchants/:id/{beneficial-owners,revalidations}`.
- AML: `/aml/screenings`, `/matches/:id/disposition`, `/cases` + evidence + propose, `/rules`, `/reporting-rules` + bindings, `/report-schemas` + compile/simulate/template/workbook/promote, `/reports` + payload/outputs/request-approval/submit/acknowledge/file, `/filing-adapters`, defaults/context catalog.
- Incidents: `/incidents` + transition/timeline/responders/actions/links/communications/report.
- Money/cases: `/adjustments`, `/cashouts/:id/process`, `/disputes`, `/operator-cases/:id/{acknowledge,resolve}`, `/gateway-inquiries/**`, `/merchants/:id/{propose-edit,suspend,reinstate,close}`, `/pending-changes`, `/detail-changes`.

### Settings and environment

`join_request.four_eyes_policy`, `onboarding.required_documents`, `kyb.refresh_policy`, `screening.watchlist`, `screening.fail_closed`, `SELF_PAYMENT_POLICY`, `calendar.holidays`, `route_health.policy`, the reporting/filing settings and the Evolution worker/flag/policy rows. `AUDIT_DATABASE_URL` controls audit mirroring; `KYB_SCANNER_MODE`/`KYB_CLAMD_ADDRESS` control scanning; `AML_MONITORING_*` controls the daily sweep.

## 6. Operational usage

### Apply a sensitive change

1. Maker proposes (`POST /adjustments`, `/merchants/:id/propose-edit`, a commission/velocity create with `proposeApproval`, etc.).
2. A different staff user with the domain checker role opens `/approvals/:id` and approves or rejects with a reason.
3. Execution commits the subject, ledger and audit; the case/source is released on rejection or expiry.
4. For emergency suspension, execute and record ratification within the window; extend once if justified.

### Onboard a merchant

Create/assist → collect profile/owners/KYB → submit → screening → checklist → decide (approval when four eyes is required) → merchant ACTIVE/KYB VERIFIED. A blocked screening or incomplete checklist blocks approval.

### Investigate AML

The screening queue gives potential matches; a disposition is audited. A confirmed match raises a case and, where applicable, suspends the merchant. Release requires the captured escrow; escalate opens a P1 case and auto-drafts an STR.

### Prepare a regulatory return

The worker drafts the report and outputs. Review the payload/narrative, generate outputs, promote the schema only when the authority contract is confirmed, request approval, then file through the adapter or record a manual submission.

## 7. Status and deviations

### Implemented

- 27 executable subjects, domain checker roles and atomic execution.
- Multi-signature/Evolution approvals, platform settings, worker/flag/config changes and cash-out approvals.
- Onboarding, KYB lifecycle/scanning and the four-eyes decision.
- Screening, AML rules, daily monitoring, case resolution and hold escrow.
- Dispute intake, chargeback/fee corrections and cash-out safeguards.
- Format-aware reporting with XML/XLSX/DOCX outputs, schema promotions and a filing gate; strict regulatory/AML parsing.
- Incidents, operator cases, inquiry schedules and source-cleared resolution.
- Confidential AML access and tipping-off guards.
- Canonical UUID maker-checker comparison, wildcard staff authority, explicit withdraw authority and immediate session/refresh-family cut-off on user/merchant/role approval execution.
- Shared route-resolver contract in `pg-guard`/`pg-gov-exec` and effective-dated settings reads.

### Partial

- **Filing contracts.** The seven baseline schemas and four returns are provisional; no FIU XSD/CBL workbook is committed.
- **Merchant-direct AML hold.** Case-only; no escrow to release.
- **Detail change coverage.** Sensitive edits are logged; not every edit carries source/request/IP.
- **Tipping-off.** Template/payload scoped, not a free-text DLP engine.

### Missing / deferred

- FIU-confirmed schemas/workbooks and production filing credentials.
- Live external filing certification per authority.
- A generic scan of operator free text for tipping-off.

### Known risks

- A direct commission/velocity create bypasses the approval queue; the UI must steer to `proposeApproval`.
- An approval of a subject whose business state changed may execute against a stale base version; base-version checks cover the supported subjects.
- Reporting aggregates are LIVE-only; a mislabelled plane would distort a return (the plane fence is the compensating control).

## 8. Verification and tests

- `pg-domain-gov` unit/golden tests — lifecycle, maker/checker, subject catalogue, multi-sig, detail diff.
- `pg-gov-exec` tests — every subject family, domain checker roles, cash-out netting against PostgreSQL, gateway gates.
- `pg-guard` golden screening tests — Arabic normalisation, match classification, suppressions.
- `pg-workers` tests — AML monitoring, KYB scan/expiry, regulatory drafts, deadline/expiry housekeeping.
- `bins/core-rs/tests/evolution_e2e.rs` — worker/flag/config/setting/cash-out approvals end to end.
- `crates/pg-workers/tests/{worker_remediation,db_workers}.rs` and `bins/core-rs/tests/worker_remediation.rs` — strict statement/MT940/CAMT.053, reconciliation/chargeback/settlement follow-ups and effective-dated settings against PostgreSQL.
- `crates/pg-guard/tests/resolver_contract.rs` — route-resolver contract checks with core checkout.
- Campaign verification (2026-12-17 closure): `pg-gov-exec` and `pg-guard` tests pass; core `admin_operations` approval-action tests pass; final fresh-PG18 + Redis workspace suite results are recorded in `project-design/TRACKER.md`. Historical baseline 2026-12-02: 5,301 passed / 3 skipped / 0 failed.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` Part IX.
- `design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md` §15–§20.
- `design/10-fixes/_0001_operator_cases.md`.
- `design/11-automation/declarative_regulatory_reporting_engine_final_design.md`.

### Code paths

- `backend-rs/crates/pg-domain-gov/src/{approval,subject,subject_v2,states}.rs`
- `backend-rs/crates/pg-gov-exec/src/{commerce,catalog_create,finance,compliance,evolution,gateway,storage}.rs`
- `backend-rs/crates/pg-guard/src/{screening,merchant_screening,aml,velocity}.rs`
- `backend-rs/crates/pg-compliance/src/**`, `pg-office/src/**`
- `backend-rs/crates/pg-domain-comms/src/{tipping_off,template_store}.rs`
- `backend-rs/bins/core-rs/src/routes/{admin_writes/**,admin_aml/**,admin_operations/**,merchant/**}`

### Generated appendices

- `project-design/appendices/{schema-catalog,migration-catalog,api-route-matrix,test-inventory}.md`

## 10. Change history

- 2026-12-19 (round-4 remediation): `pg-gov-exec` chargeback execution now enforces the cumulative refund+chargeback refundable cap, nets prior commission reversals proportionally, advances `DISPUTED` attempts to `PARTIALLY_REFUNDED`/`REFUNDED` and emits `attempt.transitioned` (chargeback) plus `payment.reversed`; refund finalization transitions a first full refund from `SUCCEEDED` to `REFUNDED`.

- 2026-12-17: provider classification immutability/policy enforcement in schema 51 and shared `pg-provider-policy`; testing-server designation is deployment attestation (production forbidden), not an approval subject.
- 2026-12-18 (round-3 remediation): login/MFA/scope throttles fail closed when the configured shared auth-state store is unavailable; session idle and 90-day absolute lifetimes and MFA-required state without a process cache are enforced; Fake Rails lifecycle events/currency isolation/observability gauges and signed backup manifests are covered in their owning parts.
- 2026-12-17 (audit remediation): canonical UUID checker comparison, wildcard staff authority, explicit approval withdraw authority, session/refresh-family cut-off on user/merchant/role changes and approval execution, refresh-family device binding/reuse revocation, shared route-resolver contract in `pg-guard`/`pg-gov-exec`, effective-dated settings readers and strict statement parsing; `DISPUTED` transitions no longer emit payment events and `PARTIALLY_REFUNDED` maps to `payment.refunded`.

- 2026-12-14 — v3opt 15: `pg-gov-exec` governance lifecycle notifications ensure the six rows (3 codes × IN_APP/EMAIL, EN) with one `jsonb_to_recordset` insert on the caller's connection before queueing, instead of one insert per row. The conflict clause is unchanged, and a failure still rolls back or retries with the caller's transaction.
- 2026-12-14 — v3opt 14: the admin merchant lifecycle (six rows: 3 codes × IN_APP/EMAIL, EN) and KYB (twenty rows) notification helpers share an `ensure_templates` batch that inserts all rows with one `jsonb_to_recordset` statement on the caller's connection (`ON CONFLICT DO NOTHING` unchanged). The swallow-and-return behaviour on a seeding failure is preserved.
- 2026-12-14 — v3opt 13: merchant KYB notifications ensure the twenty code-owned templates (five codes × IN_APP/EMAIL × EN/AR) with one pooled connection and one `jsonb_to_recordset` statement (`ON CONFLICT DO NOTHING` unchanged) before recipient reads; the connection is released before the merchant/user lookups, so no pool lease is held during them.
- 2026-12-14 — v3opt 11: `ensure_baseline_reporting_schemas` collects the resolved default bindings and inserts them with one `jsonb_to_recordset` statement (`ON CONFLICT ... DO NOTHING` unchanged) instead of one insert per seed. Schema inserts, hash computation and the transaction-scoped advisory lock are unchanged; a binding failure still rolls the whole transaction back.
- 2026-11-03: Initial canonical governance part written against the TypeScript tree.
- 2026-12-10: Added `ACCESS_ROLE` (`28` executable approval subjects in `SECURITY`) and fixed RBAC-only `USER` approvals in `pg-gov-exec::commerce` (`roleIds` / `directAuthorities` / `deniedAuthorities` execute cleanly without requiring legacy column updates, enforce self-change check before RBAC writes, and record RBAC before/after audit snapshots).
- 2026-12-02: Rewritten for the Rust implementation: 27 executable subjects including Evolution/platform-setting/cash-out, domain checker roles, daily AML monitoring, format-aware reporting/filing, incidents and the tipping-off guard. Retired the stale "missing APPLICATION/CASHOUT_REQUEST/PLATFORM_SETTING handlers" and "no daily monitoring" claims.
- 2026-12-06: fixed the AML `STRUCTURING` window query. The amount-band predicate used `QueryBuilder::separated(" OR ")`, which inserts the separator before every bind and produced `... >= OR $n OR ...` (PostgreSQL syntax error, HTTP 500 on every payment while a structuring rule was active). `push_amount_band_predicates` now builds one parenthesized `(amount >= $n AND amount < $m)` operand per band and joins them manually; a regression test asserts the SQL. Guard server errors now log SQLSTATE/constraint and the checkout route logs guard refusals with status/code/SQLSTATE, so the next database-side guard failure is diagnosable without turning on debug logging.

- 2026-12-06: reduced AML window CPU. Inlined the fixed active-status set as enum literals (a bound `text[]` parameter made PostgreSQL choose a generic plan and ignore the status index), added covering AML indexes, and added the configurable 1 s per-merchant window cache. On the test server the window read dropped from ~323 calls/43 s to ~78 calls/8.3 s; the trade-off is at most one second of window lag and is configurable.

## Campaign v2 (2026-12-08)

- Velocity windows use one `UNION ALL` aggregate for all matching rules (4-7 scans/round trips per
  initiate reduced to one; a single rule keeps the original query). Predicates and Decimal sums are
  unchanged; `AmlEvaluationContext.window_stats` is an `Arc` (no per-initiate amount-vector copy).
- 2026-12-23 (UAT redesign / R8): AML detail `ref_type::text` and case-ref search fixes; renamed resolver test to `resolver_contract.rs`.
