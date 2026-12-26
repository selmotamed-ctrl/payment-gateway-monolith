# Verifier catalog — read-only checks of real state

The UAT server runs these checks; the browser never receives product credentials. All verifiers
use only `GET` requests against the product edges with server-held sessions (no
UPDATE/INSERT/DELETE, no product session issued to the browser). Each response has this exact
shape:

```ts
export type VerificationStatus = "PASSED" | "FAILED" | "BLOCKED" | "NOT_VERIFIED";
export interface VerificationResult {
  checkId: string;
  status: VerificationStatus;
  observed: string[];          // short plain sentences, redacted
  expected: string[];          // exact expected facts for this check
  reason: string | null;       // why FAILED/BLOCKED/NOT_VERIFIED; null when PASSED
  fixHint: string | null;      // what to fix / do next; null when PASSED
  checkedAt: string;           // ISO-8601 UTC
  evidence: Array<{
    label: string;             // e.g. "GET /api/v1/admin/sandbox/mirror/attempts/<id>"
    target: string;            // product path without query secrets
    httpStatus: number | null;
    summary: string;           // redacted key facts only
  }>;
}
```

Status rules:
- `PASSED`: every expected condition was observed. `reason` and `fixHint` are `null`.
- `FAILED`: the product answered and a condition is false (product or tester state is wrong).
- `BLOCKED`: the check could not run because a prerequisite is missing (UAT credential missing,
  product service unreachable, plane mismatch). Include the exact fix.
- `NOT_VERIFIED`: the check is intentionally impossible on this host (for example remote
  two-host DR or direct mTLS from the tester seat). Never a pass. `reason` and `fixHint` are
  non-null strings with the exact `notVerifiedReason`/`notVerifiedFixHint` from `VERIFIER_SPECS`.
- Every response has non-empty `observed`, `expected` and `evidence` arrays; each evidence row has
  non-empty `label`, `target`, `summary` and `httpStatus` (or `null` for a network failure before
  HTTP). `checkedAt` is ISO-8601 UTC with `Z`.

## Request contract (`POST /api/verify/:checkId`)

- Body is JSON, max 8 KiB. Accepted shape is exactly `{}` or `{"params":{...}}`. Any other
  top-level key, a non-object `params`, a non-string value or a param longer than 256 characters
  returns HTTP 400 `{code:"INVALID_PARAMS",message:"..."}`. Unknown param keys for that checkId
  return the same 400. A known checkId with a missing required param returns HTTP 200 `FAILED`
  with `reason: "Missing required parameter: <name>."` and
  `fixHint: "Enter <name> from the case walk and press Check now again."`.
- Unknown checkId returns HTTP 404 `{code:"VERIFIER_NOT_FOUND"}`. A missing session returns 401
  `UAT_SESSION_REQUIRED`; missing/bad CSRF returns 403 `UAT_CSRF_INVALID`.
- `GET /api/verify/catalog` returns `{checks:[{checkId, expected:[...]}]}` where each `expected`
  equals the exact lines in this file and `VERIFIER_SPECS` in
  `uat-studio/catalog/l5/verifiers.ts`.

### Allowed params per checkId (any other key is 400 `INVALID_PARAMS`)

A trailing `?` marks that parameter **optional**; a key without `?` is **required** (a missing
required key returns HTTP 200 `FAILED` with the exact missing-required-parameter reason/fixHint,
while an absent optional key is accepted). `VERIFIER_SPECS` records both `params` (all allowed
keys in table order, without `?`) and `requiredParams` (keys without `?`), and gate-08 validates
both against this table.

| checkId | Allowed `params` keys |
|---|---|
| `case-a-ready` | `linkKey?` |
| `case-a-initiate` | `linkKey`, `attemptId`, `reference?` |
| `case-a-timeout` | `linkKey`, `attemptId`, `reference?` |
| `case-a-no-charge` | `attemptId`, `reference`, `linkKey?` |
| `case-a-healthy-scenario` | none |
| `case-a-bank-approve` | `attemptId`, `reference` |
| `case-a-resolved` | `attemptId` |
| `case-a-replay` | `attemptId`, `reference?` |
| `case-b-lookup` | none |
| `case-b-reviewer-list` | `caseId?` |
| `case-b-reviewer-detail` | `caseId?` |
| `case-b-operator-denied` | `caseId?` |
| `case-b-merchant-row` | `caseId?`, `reference?` |
| `case-b-same-record` | `caseId?` |
| `datalab-credentials` | none |
| `datalab-case-a-ready` | none |
| `datalab-case-b-ready` | none |
| `a13-*` (all six) | none |
| `area-a04-pay-summary` | `linkKey?` |
| `area-*` (all other area ids) | none |

## Redaction and confidential-data rule

Output, evidence summaries, observed strings and stored `uat_verification_logs.observed_json`
must never contain:
- values matching `pg_(live|test|sbx)_[A-Za-z0-9_-]+` (API tokens; `sbx_` **link keys** are public
  and allowed), `Bearer\s+\S+`, `sk_(live|test)_[A-Za-z0-9]+`, `eyJ[A-Za-z0-9_-]+\.`, header
  values, password values, `testToken`, database URLs or CSRF values;
- the **value** of `triggerReason`/`trigger_reason` or `reviewerNotes`/`reviewer_notes` (for
  example `AML_RULE:...` or reviewer note text) and any `evidence` row content/narrative. Verifier
  observed/expected text reports **key presence and presence/null state only**
  (`triggerReason key present (value not shown)`, `reviewerNotes key present (value not shown)`).
- Case reference `AML-…`, case id, subject attempt reference, merchant trade name, rule code,
  severity, status and amount are allowed in Case B verifier output because the authored UAT
  tutorial shows them; `find-case-b` returns only the narrower `Data Lab` identifiers list in
  `screens/08-data-lab.md`.

## Server sessions and fixed bases (delivered by WP-03)

`{admin}` = `UAT_ADMIN_API` default `http://127.0.0.1:4101`, paths start `/api/v1/admin/...`.
`{merchant}` = `UAT_MERCHANT_API` default `http://127.0.0.1:4102`, paths start
`/api/v1/merchant/...`. `{checkout}` = `UAT_CHECKOUT_API` default `http://127.0.0.1:4103`, paths
start `/api/v1/...`. Verifiers never call core `/internal/...` paths directly.

- **Verifier session** — `uat.verifier@pg.dev`, role `OPERATOR`, `is_maker=false,is_checker=false`,
  direct authorities exactly:
  `attempt:read`, `merchant:read`, `kyb:read`, `case:read`, `finance:read`, `settings:read`,
  `gateway:read`, `security:read`, `aml:read`, `cashout:read`, `approval:read`,
  `system:storage:read`, `sandbox:read`, `compliance:read`. Every key exists in the canonical admin
  authority catalogue; `compliance:read` is the read-only authority that makes sensitive merchant
  fields such as `kybStatus` visible to the verifier session (owner revision after WP-04 live
  gate-04 observation; still no write/maker/checker authority). This session is used by all `case-a-*` (except merchant-only calls), `case-b-*`
  reviewer checks, `a13-*` and `area-*` reads.
- **Data Lab session** — `uat.datalab@pg.dev`, role `OPERATOR`, `is_maker=true,is_checker=false`,
  direct authorities exactly: `sandbox:read`, `sandbox:write`, `sandbox:secrets`,
  `sandbox:global_reset`, `attempt:read`, `merchant:read`, `case:read`, `report_engine:run`.
  Used by `datalab-credentials`, `datalab-case-a-ready` (and `prepare-case-a` / `reset-case-a`
  actions).
- **Operator refusal session** — `uat.operator@pg.dev`, role `OPERATOR`, `is_maker=true,
  is_checker=false`, authorities exactly `role_authorities("OPERATOR")`:
  `attempt:read`, `attempt:inquire`, `case:read`, `case:write`, `merchant:read`, `kyb:read`,
  `kyb:write`, `report_engine:run`. Used only by `case-b-operator-denied` and the `find-case-b`
  `OPERATOR_ACCOUNT` preflight check.
- **Case B merchant session** — `uat.caseb.owner@uat.local`, role `MERCHANT_ADMIN`, bound to the
  Case B merchant (`10be6c18-d37b-747e-8889-0000000000e2`, merchant trade name
  `زينب الغرياني للمواد الغذائية - مصراتة`; the English legal name
  `Zainab Al-Ghariani Foodstuffs - Misrata` is secondary and is not the API `merchantName`),
  `mfa_required=false`, active. Used only by
  `case-b-merchant-row`, `case-b-same-record` and the `find-case-b` `MERCHANT_ACCOUNT` preflight.
- All sessions are in-memory in the UAT process only, never written to SQLite/logs. Login is
  `POST /api/v1/admin/auth/login` or `/api/v1/merchant/auth/login` with
  `{"identifier":email,"password":password}`; token is `data?.token ?? token`; `mfaRequired:true`
  is an error `MFA_REQUIRED`. A missing credential returns `BLOCKED` with the exact reason
  `Missing server credential: <KEY>.` and fixHint
  `Ask the operator to deploy the UAT service with LoadCredential <lower_file>.` Any upstream
  failure returns `BLOCKED` with reason
  `The product endpoint <path> could not be reached: <HTTP status or network error>.` and fixHint
  `Check the <service> service on 127.0.0.1 and press Check now again.`

Case B canonical constants: `caseId` `10be6c18-d37b-747e-8889-000000021565`, `caseRef`
`AML-00021565`, subject attempt `10be6c18-d37b-747e-8889-0000000137a4`, subject reference
`PA-MXVMDH1X-9D1A69552A`, merchant id `10be6c18-d37b-747e-8889-0000000000e2`, merchant trade name
`زينب الغرياني للمواد الغذائية - مصراتة` (the live API `merchantName` is `m.trade_name`; the
secondary English legal name is `Zainab Al-Ghariani Foodstuffs - Misrata`), rule code
`AML-SINGLE-LARGE-SYNTHV1`, amount `19530.0000`, status `IN_REVIEW`, severity `HIGH`. When
`caseId` is omitted on a Case B check it defaults to the canonical `caseId`.

## Case A verifiers (`{checkout}` public, `{admin}` verifier session)

| checkId | Source calls (GET) and JSON paths | Expected lines (`expected[]`, exact) |
|---|---|---|
| `case-a-ready` | `{checkout}/api/v1/pay/<linkKey>` → `env`, `executionPlane`, `testMode`, `amount`, `currency`, `status`, `visibleRails[].code`; `{admin}/api/v1/admin/sandbox/overview` → `plane`, `fakeRails.ok`; `{admin}/api/v1/admin/sandbox/fake-rails/scenarios` → `scenarios[]` entry `railCode == "edfali"` → `enabled`, `overallFailureChancePercent`, `phaseBreakdown.submitFailWeight`, `failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL` | `The pay summary says SANDBOX, test mode, 125.0000 LYD, and offers Edfali.` · `The Sandbox scenario for Edfali is timeout_on_confirm: failure 100%, SUBMIT 100%, Timeout hang above step TTL 100.` |
| `case-a-initiate` | `{checkout}/api/v1/pay/<linkKey>/logs/<attemptId>` → `status`; `{admin}/api/v1/admin/sandbox/mirror/attempts/<attemptId>` → `attempt.status`, `attempt.requestedAmount`, `attempt.currency`, `attempt.ledgerEntryId`, `stepLogs[].phase`, `stepLogs[].httpStatus`, `stepLogs[].outcome` | `The attempt is AWAITING_CUSTOMER for 125.0000 LYD, with an INITIATE 200 step and no ledger entry.` |
| `case-a-timeout` | `{checkout}/api/v1/pay/<linkKey>/logs/<attemptId>` → `status`; `{admin}/api/v1/admin/sandbox/mirror/attempts/<attemptId>` → `attempt.status`, `attempt.canonicalError`, `attempt.publicOutputs`, `stepLogs[].phase`, `stepLogs[].httpStatus`, `stepLogs[].outcome` | `The attempt is UNKNOWN with canonicalError starting MISSING_REQUIRED_OUTPUT, and the SUBMIT step log shows HTTP 504 UNKNOWN.` |
| `case-a-no-charge` | `{admin}/api/v1/admin/sandbox/mirror/attempts/<attemptId>` → `attempt.ledgerEntryId`, `attempt.status`; `{admin}/api/v1/admin/sandbox/mirror/finance/journal-entries?search=<attemptId>&page=1&pageSize=20` → `total`, `journalEntries[]`; `{admin}/api/v1/admin/sandbox/fake-rails/transactions?reference=<reference>&limit=20` → `{total, rows, plane}` matching row where `our_reference` contains `<reference>` → `status`, `held_amount_lyd`, `settled_amount_lyd` | `No ledger entry for the attempt; Fake Rails holds 125.0000 LYD in status AWAITING_ACTION with no settled amount; zero journal entries.` |
| `case-a-healthy-scenario` | `{admin}/api/v1/admin/sandbox/fake-rails/scenarios` → `scenarios[]` entry `railCode == "edfali"`: `enabled`, `overallFailureChancePercent`, `phaseBreakdown.submitFailWeight`, `failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL`, `latencyMs` | `The Sandbox Edfali scenario has failure 0%, latency 20–120 ms, default SUBMIT weight 40 and timeout-hang weight 14; the bank can answer again.` |
| `case-a-bank-approve` | `{admin}/api/v1/admin/sandbox/fake-rails/transactions?reference=<reference>&limit=20` → `{total, rows, plane}` matching row `our_reference` contains `<reference>` → `status`, `held_amount_lyd`, `settled_amount_lyd`; `{admin}/api/v1/admin/sandbox/mirror/attempts/<attemptId>` → `attempt.status`, `attempt.ledgerEntryId` | `The Fake Rails transaction is PAID with settled_amount_lyd 125.0000 (held amount captured).` |
| `case-a-resolved` | `{admin}/api/v1/admin/sandbox/mirror/attempts/<attemptId>` → `attempt.status`, `attempt.ledgerEntryId`, `attempt.providerReference`, `attempt.requestedAmount`, `attempt.canonicalError`; `{admin}/api/v1/admin/sandbox/mirror/finance/journal-entries?search=<attemptId>&page=1&pageSize=20` → `journalEntries[]` (`id`, `refId`); for each matching entry `{admin}/api/v1/admin/sandbox/mirror/finance/journal-entries/<entryId>` → `lines[].glAccount.accountType`, `lines[].direction`, `lines[].amount`, `totalDebit`, `totalCredit`, `balanced`, `description` | `Attempt SUCCEEDED with a ledger entry; exactly 1 entry for the attempt, 5 balanced lines (GATEWAY_CLEARING debit 125.0000, GATEWAY_FEE_EXPENSE debit 1.5000, MERCHANT_WALLET credit 121.2500, PLATFORM_INCOME credit 3.7500, GATEWAY_FEE_ACCRUAL credit 1.5000; debit = credit = 126.5000).` |
| `case-a-replay` | `{admin}/api/v1/admin/sandbox/mirror/attempts/<attemptId>` → `attempt.status`, `attempt.reference`, `attempt.linkId`, `attemptGroup.successCount`; journal list/detail as in `case-a-resolved`; Fake Rails transactions by `reference` as in `case-a-bank-approve`; attempt list for the same Sandbox link (`{admin}/api/v1/admin/sandbox/mirror/transactions?linkId=<attempt.linkId>&page=1&pageSize=20` → `transactions[]`) to assert one row on the link (a Sandbox attempt never appears in the Live `/transactions` list) | `Same attempt id is SUCCEEDED; exactly 1 journal entry (5 balanced lines, 126.5000) and 1 attempt group success; one Fake Rails transaction for the reference.` |

`case-a-ready` with no `linkKey` uses the current UAT session's `lastPreparedLinkKey`; when neither
exists it returns `FAILED` with observed line
`No prepared link key in this session; paste your sbx_ link key or run Data Lab prepare-case-a.`
and does not call the product.

Attempt-detail contract after product fix WP-17: `GET /api/v1/admin/sandbox/mirror/attempts/<id>`
returns `attempt.status`, `attempt.env`, `attempt.feeBearer`, `attempt.settlementTarget`,
`attempt.providerSource`, `attempt.providerEnvironment` as non-empty strings cast from PostgreSQL
enums (`status::text`, `env::text`, `fee_bearer::text`, `settlement_target::text`,
`provider_source::text`, `provider_environment::text`), and top-level `attemptGroup.successCount`
is incremented to `1` when finalize commits the single-success attempt group.
`GET /api/v1/admin/transactions?linkId=<uuid>&page=1&pageSize=20` (Live) and
`GET /api/v1/admin/sandbox/mirror/transactions?linkId=<uuid>&page=1&pageSize=20` (Sandbox mirror)
apply a real `linkId` filter (`payment_attempts.link_id`), returning only attempts on that link and
plane. A blank `attempt.status`, `successCount != 1` after a successful attempt, or an ignored
`linkId` is a product defect: report it and stop; never weaken the verifier to accept blank fields.
For `case-a-bank-approve`, Fake Rails `held_amount_lyd` is a display field: on `PAID` it may remain
`125.0000` or be cleared; the verifier requires status `PAID` and `settled_amount_lyd = 125.0000`
(actual account hold capture is proven by the Fake Rails account flow).

`case-a-timeout` when the attempt is `VERIFYING` and the `SUBMIT` 504 step exists returns `FAILED`
with the exact reason:
`attempt is VERIFYING: the poll-race fix from WP-08 is not deployed or a concurrent inquiry won.`
and fixHint `Rerun Action 2 on a fresh Sandbox link after WP-08 is deployed; do not resend confirm.`

## Case B verifiers (`{admin}` verifier session except where stated)

List envelope from `/api/v1/admin/aml/cases` is `{cases:[...], total, page, pageSize, nextCursor?}`.
Detail envelope from `/api/v1/admin/aml/cases/<id>` is `{case:{...}}`; the case object carries
`id`, `caseRef`, `status`, `severity`, `confidential`, `triggerReason`, `reviewerNotes`,
`subjectType`, `subjectId`, `subjectReference`, `merchantName`, `amount`, `ruleCode`,
`holdJournalEntry` (null or `{id, refType, refId, description}`) and the merged `screening`,
`regulatoryReport(s)`, `approval` fields. There is no `merchant.contactEmail` field.

| checkId | Source calls (GET) and JSON paths | Expected lines (`expected[]`, exact) |
|---|---|---|
| `case-b-lookup` | `{admin}/api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=50` → `cases[]`, `total` (after WP-05); never depend on an unfiltered first page: if `search=AML-00021565` returns 0 rows before WP-05, paginate all pages (`page=1..ceil(total/200)` with `pageSize=200`, default order `createdAt DESC`) and stop when found; select row where `id == <canonical caseId>` and `caseRef == "AML-00021565"`; require `confidential == true`, `status` in `OPEN,IN_REVIEW,PENDING_CHECKER`, `subjectType == "PAYMENT_ATTEMPT"`, non-empty `subjectId`, non-empty `subjectReference`, `merchantName == "زينب الغرياني للمواد الغذائية - مصراتة"` | `One confidential open AML case (AML-00021565) is found and only non-confidential identifiers are returned.` |
| `case-b-reviewer-list` | `{admin}/api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=50` → `cases[]`, `total` (same canonical row as `case-b-lookup`; if canonical not in first page of search results, paginate all pages deterministically); require `caseRef == "AML-00021565"`, `merchantName == "زينب الغرياني للمواد الغذائية - مصراتة"`, `confidential === true`, `status === "IN_REVIEW"`, `severity === "HIGH"`, `ruleCode === "AML-SINGLE-LARGE-SYNTHV1"`, amount `19530.0000`; also compare `{admin}/api/v1/admin/aml/cases?page=1&pageSize=50` contains same id/ref (scan pages if needed) | `The authorised compliance session lists AML-00021565 confidential IN_REVIEW HIGH rule AML-SINGLE-LARGE-SYNTHV1 amount 19530.0000 with merchant trade name زينب الغرياني للمواد الغذائية - مصراتة, and search by AML-00021565 finds the same row.` |
| `case-b-reviewer-detail` | `{admin}/api/v1/admin/aml/cases/<caseId>` → `case.id`, `case.caseRef`, `case.confidential`, `case.status`, `case.severity`, `case.merchantName`, `case.triggerReason`, `case.reviewerNotes` presence, `case.holdJournalEntry` | `GET /api/v1/admin/aml/cases/<id> returns HTTP 200 with case.confidential true, case.merchantName زينب الغرياني للمواد الغذائية - مصراتة, case.triggerReason key present (value redacted), case.reviewerNotes key present (value redacted), and case.status IN_REVIEW.` |
| `case-b-operator-denied` | Operator session: `{admin}/api/v1/admin/aml/cases/<caseId>`, `{admin}/api/v1/admin/aml/cases?page=1&pageSize=5`, `{admin}/api/v1/admin/aml/rules?page=1&pageSize=5`, `{admin}/api/v1/admin/operator-cases/<caseId>` → status and `code`/`details.required` | `All three AML calls answer 403 EDGE_AUTHORITY_DENIED with required COMPLIANCE/MLRO/aml:read/aml:write; operator-cases answers 404 OPERATOR_CASE_NOT_FOUND.` |
| `case-b-merchant-row` | Merchant session: `{merchant}/api/v1/merchant/payments?page=1&pageSize=200` → `payments[]` find row `reference == "PA-MXVMDH1X-9D1A69552A"` (or supplied `reference`; when `reference` is absent and `caseId` is supplied, read `case.subjectReference` from `{admin}/api/v1/admin/aml/cases/<caseId>` with the verifier session, defaulting to the canonical reference); fields `status`, `substatus`, `customerLabel`, `merchantId`, and absence of keys `caseRef`,`caseId`,`triggerReason`,`reviewerNotes`,`confidential`,`severity`,`evidence`; merchant token to `{admin}/api/v1/admin/aml/cases/<caseId>` → 401 `AUTH_INVALID`; merchant token to `{merchant}/api/v1/admin/aml/cases/<caseId>` → 404 | `The merchant API row has status CREATED and substatus AML_HOLD with no confidential keys; admin-edge admin AML call answers 401 AUTH_INVALID; merchant-edge admin path answers 404.` |
| `case-b-same-record` | Reviewer detail as above + merchant row as above; compare detail `case.subjectReference == "PA-MXVMDH1X-9D1A69552A"` and `case.merchantName == "زينب الغرياني للمواد الغذائية - مصراتة"` and merchant row `reference`; require merchant row has none of the confidential keys and reviewer detail has `triggerReason`/`reviewerNotes` keys present | `Reviewer detail has confidential true, merchant trade name زينب الغرياني للمواد الغذائية - مصراتة and triggerReason/reviewerNotes keys present (values redacted); the merchant row for the same attempt reference has status CREATED, substatus AML_HOLD, and none of those keys.` |

## A13 verifiers (`{admin}` verifier session)

| checkId | Source calls (GET) and JSON paths | Expected lines (`expected[]`, exact) |
|---|---|---|
| `a13-vault-summary` | `{admin}/api/v1/admin/object-storage/summary` → `health.ok`, `health.mode`, `activeKekVersion`, `totalObjects`, `countsByStatus.ACTIVE`, `activeLocksCount`, `legalHoldCount`, `quarantinePendingCount`, `scrubErrorsCount` | `Vault summary HTTP 200: health ok, mode REMOTE_MTLS, KEK version 1, ACTIVE objects equal total, legal holds 0, quarantine pending 0, scrub errors 0. Observed counts are reported.` |
| `a13-vault-controls` | `{admin}/api/v1/admin/object-storage/objects?page=1&pageSize=5` → `objects[]`, `total`; `{admin}/api/v1/admin/object-storage/access-logs?page=1&pageSize=5` → `accessLogs[]`, `total`; summary `legalHoldCount` | `Objects and access-logs lists answer HTTP 200; legal-hold count is 0 from the summary (the maintenance and legal-hold routes are POST/DELETE only and were not called).` |
| `a13-backup-overview` | `{admin}/api/v1/admin/system/backups/overview` → `configured`, `daemonReachable`, `healthy`, `engineMode`, `wal.archiveLagSeconds`, `wal.lagBytes`, `walArchiveHealthy`, `targets[].healthy`, `backups[]` (`kind`, `status`, `startedAt`, `errorMessage`), `latestDrill`, `drills[]`; `{admin}/api/v1/admin/system/backups/catalog?page=1&pageSize=20` → `runs[]`, `drills[]` | `Backup overview HTTP 200: configured, daemon reachable, healthy, engine pg-native, all targets healthy, WAL archive lag 0 seconds and 0 bytes with walArchiveHealthy true; newest full backup and newest restore drill are PASSED.` |
| `a13-delta-status` | `overview.backups[]` and `catalog.runs[]` rows: newest row with `kind == "delta"` (record observed); `status`, `errorMessage`; newest `kind == "full"` status; newest drill status | `Newest scheduled delta is PASSED, or FAILED with the exact summarize_wal = on ... "off" message; newest full backup and restore drill are PASSED.` |
| `a13-restore-drill` | newest drill from `overview.latestDrill` (fallback `catalog.drills[0]`): `status`, `balanceMismatches`, `auditBrokenLinks`, `doubleEntryDrift`, `checks.doubleEntry.ok`, `checks.balanceParity.ok`, `checks.auditChain.ok` | `Newest restore drill is PASSED; observed check counters reported (balance mismatches 0, broken audit links 0, object manifest samples restored).` |
| `a13-limits` | none (static host limit) — never calls product endpoints | `NOT VERIFIED — the deploy control-host state backup receipt (including its configured Google Drive mirror) is not exposed by any product API; a two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/restore drill are not available on this single test host.` |

Expected exact predicates for A13:
- `a13-vault-summary`: HTTP 200; `health.ok === true`; `health.mode === "REMOTE_MTLS"`;
  `activeKekVersion >= 1`; `totalObjects > 0`; `countsByStatus.ACTIVE === totalObjects`;
  `legalHoldCount === 0`; `quarantinePendingCount === 0`; `scrubErrorsCount === 0`.
- `a13-vault-controls`: `objects` and `accessLogs` arrays present (empty allowed), HTTP 200 both;
  summary `legalHoldCount === 0`.
- `a13-backup-overview`: HTTP 200; `configured === true`; `daemonReachable === true`;
  `healthy === true`; `engineMode === "pg-native"`; every `targets[]` has `healthy === true`;
  `wal.archiveLagSeconds === 0`; `wal.lagBytes === 0`; `walArchiveHealthy === true`; newest
  `backups[]` row with `kind === "full"` has `status === "PASSED"`; newest drill (`latestDrill` or
  `drills[0]`) has `status === "PASSED"`. Missing/malformed WAL fields fail (no `?? 0` fallback).
- `a13-delta-status`: newest delta row is `PASSED`, or `FAILED` with `errorMessage` containing
  `delta backup needs summarize_wal = on` and `off`; newest full and newest drill are `PASSED`.
- `a13-restore-drill`: newest drill `status === "PASSED"`; `balanceMismatches === 0`;
  `auditBrokenLinks === 0`; `doubleEntryDrift` equals zero decimal (`0.0000` or `0`);
  `checks.doubleEntry.ok === true`, `checks.balanceParity.ok === true`,
  `checks.auditChain.ok === true`; if object-manifest fields exist they are reported in observed.
- `a13-limits`: always `NOT_VERIFIED` with `reason` exactly `Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt; a two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/restore drill are not available on this single test host.` (without the `NOT VERIFIED — ` prefix shown in the expected line), `fixHint` exactly `Review the single-host limits on /notes and in A13 Action 6; do not claim two-host recovery from this one host.`, and observed single-host facts (the live targets list is dynamic; for example `Single host targets: local-repo, postgres-primary, wal-stream-postgres_core.`). It never calls the product.

## Data Lab verifiers

| checkId | Source calls (GET) and JSON paths | Expected lines (`expected[]`, exact) |
|---|---|---|
| `datalab-credentials` | Data Lab session login `POST /api/v1/admin/auth/login`; `{admin}/api/v1/admin/sandbox/overview` → `plane`, `fakeRails.ok` | `Data Lab admin login succeeds, the Sandbox overview reports plane SANDBOX, and Fake Rails is reachable.` |
| `datalab-case-a-ready` | Uses the current session's `lastPreparedLinkKey`; `{checkout}/api/v1/pay/<key>` → `env`, `status`, `testMode`, `amount`, `currency`, `visibleRails[].code`; `{admin}/api/v1/admin/sandbox/fake-rails/scenarios` → `scenarios[]` `railCode == "edfali"` → `overallFailureChancePercent`, `phaseBreakdown.submitFailWeight`, `failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL`; `{admin}/api/v1/admin/sandbox/overview` → `plane` | `The link returned by prepare-case-a is a fresh 125.0000 LYD Sandbox link for edfali with timeout_on_confirm active and the link status PENDING.` |
| `datalab-case-b-ready` | Same lookup as `case-b-lookup`; operator login + `{admin}/api/v1/admin/auth/me` → `principal.role`, `principal.authorities` equals the 8-operator list with no `aml:*`, no `aml.read_confidential`, no `*`; Case B merchant login + `{merchant}/api/v1/merchant/payments?page=1&pageSize=1` → `payments[0].merchantId == "10be6c18-d37b-747e-8889-0000000000e2"` | `The seeded confidential case AML-00021565 is readable and the non-AML OPERATOR and owning-merchant accounts exist.` |

`datalab-case-a-ready` checks link `status === "PENDING"` (it never checks a use counter: the
seed link is infinite-use with `use_count=1000000`). With no `lastPreparedLinkKey` in the current
session it returns `BLOCKED` with reason
`No prepared link from prepare-case-a exists in this session.` and fixHint
`Run Data Lab prepare-case-a first or press Check now on Case A with a fresh sbx_ link.`

## Area verifiers (one per area; all GETs with the verifier session unless stated)

| checkId | Source calls (GET) and JSON paths | Expected lines (`expected[]`, exact) |
|---|---|---|
| `area-a01-jobs-outbox` | `{admin}/api/v1/admin/system/jobs-outbox/summary` → top-level `unpublishedOutbox`, `auditOutboxQueued`, `jobs24h` object, `failedNotifications`, `ledger` object | `Jobs & Outbox summary answers HTTP 200 with unpublishedOutbox, auditOutboxQueued, jobs24h, failedNotifications and ledger fields.` |
| `area-a02-routes` | `{admin}/api/v1/admin/routes/summary` → `total`, `byStatus`, `byHealth`; `{admin}/api/v1/admin/routes?page=1&pageSize=30` → `routes[]` count, `status`, `effectiveHealthState`, `gatewayHealthState`, `blockedByGateway` | `Routes summary answers HTTP 200 with 20 routes, byHealth counts, and at least 1 route is ACTIVE with a non-empty effectiveHealthState.` |
| `area-a03-merchants` | `{admin}/api/v1/admin/merchants/summary` → `summary.total`, `summary.byStatus`; `{admin}/api/v1/admin/merchants?page=1&pageSize=100&search=Development` → `merchants[]` row `tradeName == "Development Test Merchant"`, `status`, `kybStatus` | `Merchants summary answers HTTP 200 with summary.total greater than 0; Development Test Merchant is ACTIVE with KYB VERIFIED.` |
| `area-a04-pay-summary` | `{checkout}/api/v1/pay/<linkKey>` (default `PLSYNTHV0000519`) → `visibleRails[]`, `currency`, `status` | `Public pay summary answers HTTP 200 with visible rails and LYD currency.` |
| `area-a05-transactions` | `{admin}/api/v1/admin/transactions?page=1&pageSize=1` → `total`, `transactions[]`; `{admin}/api/v1/admin/transactions/summary` → `total24h`, `settled24h`, `failed24h` | `Transactions list answers HTTP 200 with a total greater than 0 and the summary reports total24h, settled24h and failed24h.` |
| `area-a06-journal-entry` | `{admin}/api/v1/admin/finance/journal-entries?page=1&pageSize=1` → `journalEntries[]` first `id`; `{admin}/api/v1/admin/finance/journal-entries/<id>` → `balanced`, `totalDebit`, `totalCredit` | `Journal entries list answers HTTP 200 with at least one entry and the newest entry balanced.` |
| `area-a07-cashouts` | `{admin}/api/v1/admin/cashouts?page=1&pageSize=1` → `total`, `cashouts[]`; `{admin}/api/v1/admin/cashouts/summary` → `totalOpen`, `pendingCount` | `Cash-outs list answers HTTP 200 with a total greater than 0 and the summary reports totalOpen and pendingCount.` |
| `area-a08-approvals` | `{admin}/api/v1/admin/approvals/summary` → `totalPending`, `byState` (object), `byDomain` (array of `{domain, count}` objects) | `Approvals summary answers HTTP 200 with totalPending greater than 0, a byState object and a byDomain array of {domain,count} objects.` |
| `area-a09-aml-queue` | `{admin}/api/v1/admin/aml/cases?page=1&pageSize=5` → `cases[]` count where `confidential === true` | `AML cases list answers HTTP 200 with at least one confidential case.` |
| `area-a10-aml-reports` | `{admin}/api/v1/admin/aml/reports?page=1&pageSize=10` → `reports[]`, `total`; `{admin}/api/v1/admin/aml/reports/summary` → `total`, `drafts` | `AML reports list and summary answer HTTP 200 with total greater than 0 and drafts greater than 0.` |
| `area-a11-operator-cases` | `{admin}/api/v1/admin/operator-cases/summary` → `summary.total`, `summary.open`, `summary.byState` | `Operator cases summary answers HTTP 200 with summary.total greater than 0.` |
| `area-a12-fake-rails` | `{admin}/api/v1/admin/sandbox/overview` → `plane`, `reference.ready`, `reference.rails`; `{admin}/api/v1/admin/sandbox/fake-rails/scenarios` → `scenarios[]` length | `Sandbox overview reports plane SANDBOX with reference ready and 20 rails; scenarios list contains 20 rail entries.` |
| `area-a14-platform-settings` | `{admin}/api/v1/admin/settings` → `settings[]` non-empty; `/api/v1/admin/config/v1/definitions`, `/api/v1/admin/feature-flags`, `/api/v1/admin/workers/v1` → HTTP 200 JSON object/array | `Settings array is non-empty and the config definitions, feature flags and workers endpoints answer HTTP 200.` |
| `area-a15-users` | `{admin}/api/v1/admin/users?search=uat.operator@pg.dev&page=1&pageSize=5` → `users[]` row email `uat.operator@pg.dev`, `role`, `effectiveAuthorities[]` | `Users list answers HTTP 200; uat.operator@pg.dev is OPERATOR with 8 authorities, no aml:* and no wildcard.` |
| `area-a16-communication` | `{admin}/api/v1/admin/settings/communication/status` → `status.email.enabled`, `status.email.configured`, `status.sms.enabled` | `Communication status answers HTTP 200 with status.email enabled/configured true and status.sms.enabled false.` |
| `area-a17-portals` | GET `{adminPortal}/`, `{merchantPortal}/`, `{checkoutPortal}/pay/PLSYNTHV0000519`, `{fakeRailsPortal}/` (TLS verification disabled only for loopback internal cert) → HTTP status | `Admin, Merchant, Checkout and Fake Rails portals each answer HTTP 200 with their portal HTML.` |
| `area-a18-guide` | GET `{adminPortal}/guide` → HTML 200; `{admin}/api/v1/admin/academy/progress` → 200 | `Admin portal /guide answers HTTP 200 and GET /api/v1/admin/academy/progress answers HTTP 200.` |

For area-a18-guide, observed also states
`Guide article/term counts are client-side: NOT VERIFIED by API.` — this is an observed note, not
a failure.

## Exact `FAILED` reason and `fixHint` per checkId

A verifier whose expected predicate is false returns `status: "FAILED"` with the row below as
`reason`/`fixHint` (the observed array names the specific mismatch; `reason` is the exact string):

| checkId | `reason` | `fixHint` |
|---|---|---|
| `case-a-ready` | `Not ready yet — the bank is not quiet, or the link is not a fresh 125.0000 LYD Sandbox link.` | `Read the red observed items, fix preparation (R1–R3 or Data Lab prepare-case-a), then press Check now again.` |
| `case-a-initiate` | `The attempt is not AWAITING_CUSTOMER for 125.0000 LYD with an INITIATE 200 step and no ledger entry.` | `Use a fresh Sandbox link and confirm the attempt id matches the INITIATE step.` |
| `case-a-timeout` | `The attempt is not UNKNOWN with a SUBMIT 504 step and MISSING_REQUIRED_OUTPUT canonicalError.` (or the exact VERIFYING reason above) | `Rerun Action 2 on a fresh Sandbox link after WP-08 is deployed; do not resend confirm.` |
| `case-a-no-charge` | `A ledger entry exists or Fake Rails does not hold 125.0000 LYD as AWAITING_ACTION with no settled amount.` | `Check the timeout preset and use a fresh attempt; a journal entry here is a money defect — stop.` |
| `case-a-healthy-scenario` | `The Sandbox Edfali scenario is not the Healthy baseline (failure 0%, SUBMIT weight 40, timeout-hang weight 14).` | `Apply Healthy baseline on Edfali on the Sandbox plane (Recipe R4) and press Check now again.` |
| `case-a-bank-approve` | `The Fake Rails transaction is not PAID with settled_amount_lyd 125.0000 and held amount captured.` | `Approve the held transaction (Recipe R5) and press Check now again.` |
| `case-a-resolved` | `The attempt is not SUCCEEDED with exactly one balanced 5-line journal entry of 126.5000.` | `Ensure Edfali is Healthy, approve the transaction, run the status inquiry, then press Check now again; a second entry is a P0 defect — stop.` |
| `case-a-replay` | `Replay produced a different attempt id, more than one attempt group success, more than one journal entry or more than one Fake Rails transaction.` | `Record the ids and stop; do not retry money steps.` |
| `case-b-lookup` | `No seeded confidential open AML case AML-00021565 was found.` | `Ensure the Live synthetic seed ran and check the Live plane; report the missing seed.` |
| `case-b-reviewer-list` | `The authorised compliance session did not find AML-00021565 as IN_REVIEW, HIGH, AML-SINGLE-LARGE-SYNTHV1, 19530.0000, or case-ref search returned no row.` | `Deploy WP-05 and recheck the seed; clear filters and scan the queue.` |
| `case-b-reviewer-detail` | `GET /api/v1/admin/aml/cases/<id> did not return HTTP 200 with case.confidential true, triggerReason and reviewerNotes keys present, and case.status IN_REVIEW.` | `HTTP 500 means WP-05 ref_type::text is not deployed; HTTP 404 means wrong case id or plane.` |
| `case-b-operator-denied` | `An AML call did not return 403 EDGE_AUTHORITY_DENIED with the required array or operator-cases did not return 404 OPERATOR_CASE_NOT_FOUND.` | `This is a P1 confidentiality defect; record account, role and body and stop.` |
| `case-b-merchant-row` | `The merchant payments row is missing or carries confidential keys, or an admin AML call was not refused with 401/404.` | `Check the Case B merchant binding (core-rs admin seed-uat); a leaked key is a P1 confidentiality defect — stop.` |
| `case-b-same-record` | `The reviewer detail and merchant row do not refer to the same subject attempt or the field split does not match.` | `Record both redacted payloads and stop.` |
| `a13-vault-summary` | `Object-storage summary did not return HTTP 200 with health ok, mode REMOTE_MTLS, ACTIVE count equal total, and zero legal holds, quarantine and scrub errors.` | `Check the object-storage daemon and admin edge; report the observed response.` |
| `a13-vault-controls` | `Object-storage objects or access-logs list did not return HTTP 200, or summary legal-hold count was not 0.` | `Record the failing path and HTTP status; do not press control buttons.` |
| `a13-backup-overview` | `Backup overview did not return configured, reachable, healthy pg-native with healthy targets, wal.archiveLagSeconds 0, wal.lagBytes 0, walArchiveHealthy true, and PASSED newest full backup and drill.` | `Check the backup daemon and admin edge; a FAILED drill is a P1 finding — record ids and stop.` |
| `a13-delta-status` | `Newest scheduled delta is neither PASSED nor FAILED with the exact summarize_wal = on ... "off" message, or newest full backup/drill is not PASSED.` | `Record the exact error text; do not claim summarize_wal unless the exact message matches.` |
| `a13-restore-drill` | `The newest restore drill is missing or not PASSED, or balanceMismatches/auditBrokenLinks are not 0.` | `Record the drill id and stop; do not trigger a drill.` |
| `datalab-credentials` | `Data Lab credentials or Sandbox plane checks failed.` | `Read the failing check detail; an operator must deploy the missing credential or fix the Sandbox core.` |
| `datalab-case-a-ready` | `No prepared link from prepare-case-a exists in this session, or the link/scenario is not the prepared timeout state.` | `Run Data Lab prepare-case-a again or paste the fresh sbx_ link key.` |
| `datalab-case-b-ready` | `The confidential case, non-AML OPERATOR account or owning-merchant fixture is missing or wrong.` | `Run core-rs admin seed-uat and ensure the Live synthetic seed ran.` |
| `area-a01-jobs-outbox` | `Jobs & Outbox summary did not answer HTTP 200 with the required counter and ledger fields.` | `Check the admin edge and core; record the failing HTTP status.` |
| `area-a02-routes` | `Routes summary did not return 20 routes with byHealth counts and at least one ACTIVE route with effectiveHealthState.` | `Ensure the Live emulated provider seed ran and routes are healthy.` |
| `area-a03-merchants` | `Merchants summary did not return summary.total greater than 0, or Development Test Merchant was not found as ACTIVE with KYB VERIFIED.` | `Run the base seeder (seed base) and check the Live database.` |
| `area-a04-pay-summary` | `The pay summary endpoint did not answer HTTP 200 with visible rails in LYD.` | `Use a fresh pending sbx_ link from Case A preparation or the seeded PLSYNTHV0000519 link.` |
| `area-a05-transactions` | `Transactions list or summary did not answer HTTP 200 with a positive total and numeric summary counters.` | `Ensure the Live synthetic seed ran.` |
| `area-a06-journal-entry` | `Journal entries list did not answer HTTP 200 with a balanced newest entry.` | `Ensure the Live synthetic seed ran; check the ledger data.` |
| `area-a07-cashouts` | `Cash-outs list or summary did not answer HTTP 200 with a positive total and counter fields.` | `Ensure the Live synthetic seed ran.` |
| `area-a08-approvals` | `Approvals summary did not answer HTTP 200 with totalPending greater than 0, byState object and byDomain array of {domain,count}.` | `Ensure the Live synthetic seed ran.` |
| `area-a09-aml-queue` | `AML cases list did not answer HTTP 200 with at least one confidential case.` | `Ensure the Live synthetic seed ran.` |
| `area-a10-aml-reports` | `AML reports list/summary did not answer HTTP 200 with a positive total and drafts greater than 0.` | `Ensure the regulatory seed/worker data exists on the Live plane.` |
| `area-a11-operator-cases` | `Operator cases summary did not answer HTTP 200 with summary.total greater than 0.` | `Ensure the Live synthetic seed ran.` |
| `area-a12-fake-rails` | `Sandbox overview or scenarios did not report plane SANDBOX, reference ready, 20 rails and 20 scenario rows.` | `Run the Sandbox provider seed and check the Fake Rails control service.` |
| `area-a14-platform-settings` | `Settings was empty or the config definitions, feature flags or workers endpoints did not all answer HTTP 200.` | `Check the admin edge and evolution tables; reload once for lazy seeding.` |
| `area-a15-users` | `Users list did not show uat.operator@pg.dev as OPERATOR with 8 non-AML authorities.` | `Run core-rs admin seed-uat on the Live database.` |
| `area-a16-communication` | `Communication status did not answer HTTP 200 with status.email enabled/configured true and status.sms.enabled false.` | `Check communication settings and SMTP on the local test server.` |
| `area-a17-portals` | `At least one of the four portals did not answer HTTP 200 with portal HTML.` | `Check nginx and the portal release; re-run the local update deploy.` |
| `area-a18-guide` | `Admin portal /guide or /api/v1/admin/academy/progress did not answer HTTP 200.` | `Check the Admin portal release and the verifier session.` |
| `a13-limits` | `This check is always NOT VERIFIED on this single test host and never fails.` | `No fix applies; read the single-host limits on /notes and in A13 Action 6.` |

`a13-limits` is always `NOT_VERIFIED` and never `FAILED`; its two required `VERIFIER_SPECS`
schema strings are the fixed values in its row above (enforced by gate-08).

`BLOCKED` uses the exact credential/network templates above plus `PLANE_MISMATCH` with reason
`The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.`
and fixHint `Check the Sandbox core on port 4005 and the admin edge sandbox pool.`
