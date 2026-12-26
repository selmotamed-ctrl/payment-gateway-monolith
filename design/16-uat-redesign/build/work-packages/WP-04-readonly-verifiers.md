# WP-04 — Read-only verifier engine and catalog (all check ids)

**Goal:** implement `POST /api/verify/:checkId` running every verifier in `data/verifiers.md`
against real product APIs with server-held sessions, returning the exact `VerificationResult`
shape, with redaction and honest `FAILED`/`BLOCKED`/`NOT_VERIFIED`.

**Requirements / coverage:** R3, R4, R6, I3; C-01–C-63 verifier rows. **Depends on:** WP-01,
WP-02, WP-03 for build and deployment. WP-05, WP-06, WP-07, WP-08 and WP-17 are **not** build
dependencies; they are only required for the later live product checks in gate-03/04/05 (AML
search/detail, Case A Actions 1–7 and attempt projection/group/link filter). Implement in the
fixed order at step 4, deploy the rebuilt UAT bundle with the WP-03 local test deploy command, then
run gate-11; gate-03's live `find-case-b` uses the deterministic search/pagination lookup and
passes after WP-04 (the `case-b-reviewer-list` search row is verified once WP-05 is deployed);
gate-04 runs after WP-05..WP-08 and WP-17 are deployed (full live Case A Actions 1–7). Retain `readOnly: true` on the verifier
`ProductClient` so a future verifier cannot issue a write.

**Read first:** `build/data/verifiers.md`; `build/data/expected-states.md`; `build/data/steps.md`;
`build/data/steps.md` screen metadata; `build/screens/00-shell-navigation.md`;
`uat-studio/server/product-client.ts`; `uat-studio/catalog/l5/{types,verifiers,index}.ts`;
exact core route/response files:
`bins/core-rs/src/routes/{admin_operations/attempts.rs,admin_aml.rs,admin_aml/view.rs,admin_ledger/journal.rs,admin_system/storage.rs,admin_extras/backups.rs,admin_system/dashboard.rs,admin_operations/operator_cases.rs,admin_operations/approvals.rs,admin_commerce/merchants.rs,admin_commerce/summaries.rs,checkout/pay.rs,checkout/service.rs}`;
`bins/admin-edge/src/{routes,dispatch,sandbox}.rs`; `backend-rs/bins/core-rs/routes-policy.json`.

**API path rule:** verifier code calls full edge routes only through the read-only GET helpers
on `ctx.clients` that prepend the fixed edge prefixes: `ctx.clients.verifier.adminGet("/aml/cases")`
→ `{admin}/api/v1/admin/aml/cases`; `ctx.clients.caseBOwner.merchantGet("/payments")` →
`{merchant}/api/v1/merchant/payments`; `ctx.clients.verifier.checkoutGet("/pay/<key>")` →
`{checkout}/api/v1/pay/<key>`; `ctx.clients.operator.operatorGet("/auth/me")` →
`{admin}/api/v1/admin/auth/me`; portal HTML via `ctx.clients.verifier.publicGet(url, opts)`.
For the explicit cross-edge negative assertions use the only full-path helper
`ctx.clients.<identity>.edgeGet(plane, fullPath)` where `plane` is `"admin" | "merchant" |
"checkout"` and `fullPath` starts with `/api/v1/` (no token parameter, no base override; it sends
`GET` with that client's own identity token to the fixed configured edge base and returns
`ProductResponse` status/body/code even for 401/404). Never call `.request(...)`, never call any
write/login helper, never pass a token, never construct a client. Never call `/internal/...` core
paths from a verifier. The exact source calls and JSON paths are those in `data/verifiers.md` (for example AML case detail is
`{case:{...}}`, attempt detail is `{attempt:{...}, stepLogs:[...], attemptGroup:{successCount}}`
with `attempt.status`, `attempt.env`, `attempt.feeBearer`, `attempt.settlementTarget`,
`attempt.providerSource`, `attempt.providerEnvironment` textual after WP-17, plus
`attempt.canonicalError`, `attempt.requestedAmount`, `attempt.ledgerEntryId`,
`attempt.publicOutputs`; object storage summary is
`health.mode` / `activeKekVersion` / `countsByStatus` / `activeLocksCount` / `legalHoldCount` /
`quarantinePendingCount` / `scrubErrorsCount` / `totalObjects`, backup overview is `configured` /
`daemonReachable` / `healthy` / `engineMode` / `wal.archiveLagSeconds` / `wal.lagBytes` /
`walArchiveHealthy` / `targets[].healthy` / `backups` / `latestDrill` / `drills`, journal list is
`journalEntries[]` and detail is `balanced` / `lines[].glAccount.accountType` / `direction` /
`amount` / `totalDebit` / `totalCredit` / `description`, merchant payments list is
`payments[]`, Fake Rails transaction list is `{total, rows, plane}` with snake_case row fields
`our_reference` / `status` / `held_amount_lyd` / `settled_amount_lyd`, and the link attempt list
is `transactions[]` from `/api/v1/admin/transactions?linkId=...` with a real `linkId` filter from
WP-17). There is no `system/backups/runs/<id>` or `/attempts` list route; never call them. For
AML case lookup (`case-b-lookup`, `case-b-reviewer-list`, `datalab-case-b-ready`, `find-case-b`)
use deterministic canonical lookup: `search=AML-00021565` after WP-05, with a full-page
`pageSize=200` scan fallback when search returns 0 before WP-05; never depend on an unfiltered
first page of 50.

**Create:**
- `uat-studio/catalog/l5/verifiers.ts` — fill `VERIFIER_SPECS` from `data/verifiers.md`: one
  entry for each of the 40 checkIds with `{checkId, params, requiredParams, expected, failedReason,
  failedFixHint, notVerifiedReason?, notVerifiedFixHint?}` exactly as authored. `params` is every
  allowed key from the `### Allowed params per checkId` table (in table order, without `?`);
  `requiredParams` is the subset of keys without a trailing `?` in that table (table order;
  `a13-*` applies to all six a13 ids and `area-*` to every area id other than
  `area-a04-pay-summary`). `VERIFIER_IDS` in `index.ts` is
  the sorted list of its keys (40). `getExpected(checkId)` returns `VERIFIER_SPECS[checkId].expected`.
  `a13-limits` also carries its authored fixed `failedReason`/`failedFixHint` schema strings from
  its row in `data/verifiers.md` (it is always `NOT_VERIFIED`, never `FAILED`; gate-08 enforces
  all 40 failure-table rows).
- `uat-studio/server/verifiers/types.ts` — re-export `VerificationResult`, `VerificationStatus`
  from `catalog/l5/types.ts`.
- `uat-studio/server/verifiers/registry.ts` — `export const VERIFIER_IDS` exactly matching the 40
  checkIds in `data/verifiers.md`; `export const PARAMS_BY_CHECK: Record<string, { allowed: string[]; required: string[] }>`
  derived from `VERIFIER_SPECS` (`allowed = spec.params`, `required = spec.requiredParams`, same
  order);
  `export async function runVerifier(checkId, params, ctx): Promise<VerificationResult>`. Unknown
  checkId → 404 `{code:"VERIFIER_NOT_FOUND"}`. `ctx` carries `clients` = the `VerifierClients`
  container `{ verifier, datalab, operator, caseBOwner }`, session's `lastPreparedLinkKey`, and
  `now`. The read-only clients are constructed in `server/product-client.ts` by the exported
  factory `createReadOnlyClients({ readOnly: true })` which constructs all four clients with
  explicit literal `new ProductClient({ readOnly: true, identity: ..., ... })` and performs
  session establishment/lazy login inside `product-client.ts`; `routes/verify.ts` imports that
  factory, calls it, and passes the returned `{ verifier, datalab, operator, caseBOwner }` as
  `ctx.clients` (it contains the literal `readOnly` option and no `new ProductClient`, `fetch(`,
  login call, `.request(` or database/fs access). Verifier modules and `routes/verify.ts` never
  call `loginAdmin`/`loginMerchant`/`loginOperator`/`loginVerifier`/`loginCaseBOwner` or any
  write helper, never call `request(...)` (raw transport), never call `new ProductClient`, never
  call `fetch(`, and never call any `POST`/`PUT`/`PATCH`/`DELETE` method; they only call the
  GET helpers on `ctx.clients.<identity>` (`adminGet`, `merchantGet`, `checkoutGet`,
  `operatorGet`, `edgeGet`, `publicGet`) — gate-11 enforces this statically (including `.request(`,
  bracket/dynamic property access and factory construction checks) and dynamically (verifier
  context rejects writes with `READ_ONLY_VIOLATION`).
  - Request validation happens in `routes/verify.ts`: body must be `{}` or `{params:{...}}` with
    only string values ≤256 chars; any other top-level key, unknown param key for the checkId, or
    non-string → 400 `INVALID_PARAMS` with message `Invalid parameter: <key>.` Allowed and required
    keys come from `PARAMS_BY_CHECK[checkId]` (derived from `VERIFIER_SPECS.params` /
    `requiredParams`, never re-derived ad hoc). A missing required param (for example `attemptId`
    on `case-a-initiate`) returns HTTP 200 `FAILED` with
    `reason: "Missing required parameter: <name>."` and
    `fixHint: "Enter <name> from the case walk and press Check now again."` An absent optional
    param (a key with `?` in `data/verifiers.md`, for example `reference?` on `case-a-initiate` or
    `linkKey?` on `case-a-ready`) is accepted and follows the check-specific fallback rule.
  - Every check returns HTTP 200 with a `VerificationResult` even on `FAILED`/`BLOCKED`/
    `NOT_VERIFIED`; network/credential errors become `BLOCKED` with the exact templates in
    `data/verifiers.md`; only unknown checkId or bad session/params returns 4xx.
  - `checkedAt = new Date().toISOString()`; `observed`, `expected`, `evidence` are never empty;
    each evidence row has non-empty `label`, `target`, `summary` and `httpStatus` (number or null).
    `summary` passes `redactString`; never include raw tokens or the values of `triggerReason` /
    `reviewerNotes` (presence only; `evidence` rows/narratives never output). `FAILED` uses the
    exact `failedReason`/`failedFixHint` from `VERIFIER_SPECS`; `PASSED` has `reason:null,
    fixHint:null`; `BLOCKED` uses the exact credential/network templates; `a13-limits` is always
    `NOT_VERIFIED` with its exact reason/fixHint and never calls the product.
- `uat-studio/server/verifiers/case-a.ts`, `case-b.ts`, `a13.ts`, `areas.ts`, `datalab.ts` — one
  function per checkId using the exact source/expected rules in `data/verifiers.md`. Additional
  exact rules:
  - `case-a-ready`: if `params.linkKey` is absent, use the current UAT session's
    `lastPreparedLinkKey`; if neither exists return `FAILED` with expected lines from
    `VERIFIER_SPECS` and the exact observed line
    `No prepared link key in this session; paste your sbx_ link key or run Data Lab prepare-case-a.`
    If the pay summary/scenario request answers non-200 (for example 404 after reset) or the test
    data is absent, return `FAILED` with the standard failed reason; reserve `BLOCKED` for missing
    credential/network/plane failures. Check pay summary + overview `plane == "SANDBOX"` + scenarios entry `railCode == "edfali"`
    with `enabled == true`, `overallFailureChancePercent == 100`,
    `phaseBreakdown.submitFailWeight == 100`,
    `failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL == 100`. Observed lines include
    `env=SANDBOX`, `executionPlane=SANDBOX`, `testMode=true`, `amount=125.0000 LYD`,
    `visible rail edfali`, `overview plane=SANDBOX`, and the scenario values (100/100/100).
  - `case-a-timeout`: if attempt `status == "VERIFYING"` and a `SUBMIT` step with `httpStatus`
    504 exists, return `FAILED` with the exact reason
    `attempt is VERIFYING: the poll-race fix from WP-08 is not deployed or a concurrent inquiry won.`
    and fixHint `Rerun Action 2 on a fresh Sandbox link after WP-08 is deployed; do not resend confirm.`
    If `UNKNOWN` but `attempt.canonicalError` is absent or does not start `MISSING_REQUIRED_OUTPUT`,
    `FAILED` with the standard failed reason.
  - `case-a-healthy-scenario`: expected `enabled == true`,
    `overallFailureChancePercent == 0`, `phaseBreakdown.submitFailWeight == 40`,
    `failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL == 14`, latency `min == 20`, `max == 120`.
    It must PASS after Healthy baseline and FAIL while timeout is active.
  - `case-a-resolved`/`case-a-replay`: journal list via
    `{admin}/api/v1/admin/sandbox/mirror/finance/journal-entries?search=<attemptId>&page=1&pageSize=20`
    (list key is exactly `journalEntries[]`; detail has `lines[].glAccount.accountType`); detail lines from `glAccount.accountType`; compare
    directions/amounts/balanced totals exactly.
  - `case-b-*`: read `cases[]` from list and `case` from detail wrapper; canonical case selection
    as in `data/verifiers.md` (search `AML-00021565` with full pagination fallback if needed;
    never pick an arbitrary first row; require `merchantName === "زينب الغرياني للمواد الغذائية - مصراتة"`,
    the live API `trade_name`, with the English legal name only secondary);
    `reviewerNotes` and `triggerReason` are presence-only; observed lines
    for list/detail include the concrete caseRef `AML-00021565`, status `IN_REVIEW`, severity
    `HIGH`, rule code `AML-SINGLE-LARGE-SYNTHV1`, amount `19530.0000` (list) and the presence
    phrases `confidential true`, `status IN_REVIEW`, `triggerReason key present (value not shown)`,
    `reviewerNotes key present (value not shown)` (detail); operator checks expect `403 EDGE_AUTHORITY_DENIED` with `details.required` containing
    the four strings and `operator-cases` 404 `OPERATOR_CASE_NOT_FOUND`. `case-b-merchant-row`
    (and the merchant row read in `case-b-same-record`) uses exactly:
    `ctx.clients.caseBOwner.merchantGet("/payments?page=1&pageSize=200")` for the merchant row;
    `ctx.clients.verifier.adminGet("/aml/cases/<caseId>")` when it needs `subjectReference`;
    `ctx.clients.caseBOwner.edgeGet("admin", "/api/v1/admin/aml/cases/<caseId>")` expecting
    `status === 401` and JSON `code === "AUTH_INVALID"`; and
    `ctx.clients.caseBOwner.edgeGet("merchant", "/api/v1/admin/aml/cases/<caseId>")` expecting
    `status === 404` and JSON `code === "NOT_FOUND"`. No token is read or passed.
  - `a13-*`: exact summary/overview/catalog paths in `data/verifiers.md`; no POST/DELETE routes
    are ever called; `a13-limits` never calls the product. Observed lines for `a13-vault-summary`
    include `health.mode=REMOTE_MTLS` and the observed counts; `a13-backup-overview` observed
    includes `engineMode=pg-native`, numeric `wal.archiveLagSeconds=0`, `wal.lagBytes=0`,
    `walArchiveHealthy=true`, `newest full PASSED` / `newest drill PASSED`, and fails if any of
    those WAL fields are missing (never `?? 0`); `a13-limits` returns `NOT_VERIFIED` with
    `reason` exactly `Deploy control-host state backup (including its configured Google Drive
    mirror) is not exposed by any product API receipt; a two-host restore drill, cross-host
    recovery and a separate Sandbox-plane backup/restore drill are not available on this single
    test host.` and `fixHint` exactly `Review the single-host limits on /notes and in A13 Action 6;
    do not claim two-host recovery from this one host.` (also stored as
    `VERIFIER_SPECS["a13-limits"].notVerifiedReason`/`notVerifiedFixHint`; the expected line keeps
    the `NOT VERIFIED — ` display prefix; configured `DEPLOY_STATE_BACKUP_*` does not make the
    receipt product-verifiable); `a13-limits` observed lists the dynamic target ids (for example
    `local-repo`, `postgres-primary`, `wal-stream-postgres_core`); `case-a-healthy-scenario`
    observed includes `overallFailureChancePercent=0`, `SUBMIT weight 40`, `timeout-hang weight 14`.
  - `area-*`: exact edge GET paths and response keys in `data/verifiers.md`; `area-a17-portals`
    and `area-a18-guide` fetch portal HTML through `ctx.clients.verifier.publicGet(url, opts)`
    (a `publicGet` method on every `ProductClient`; `ctx.clients` is the container
    `{ verifier, datalab, operator, caseBOwner }`, so `ctx.clients.verifier.publicGet(...)` is the
    fixed call surface; never call `fetch(` inside a verifier module; gate-11 forbids it) and
    pass `{ allowLoopbackSelfSigned: true }` only for the loopback Fake Rails portal
    `https://127.0.0.1:8447`; `area-a18-guide` appends the observed line about client-side Guide
    counts being `NOT VERIFIED` by API. The exact area JSON fields in `data/verifiers.md` include
    `area-a01` `unpublishedOutbox`, `auditOutboxQueued`, `jobs24h`, `failedNotifications`, `ledger`;
    `area-a02` summary `total`/`byStatus`/`byHealth` and rows `status`/`effectiveHealthState`/`gatewayHealthState`/`blockedByGateway`;
    `area-a03` nested `summary.total`/`summary.byStatus` (wrapper `{summary:{...}}`) and merchant row `tradeName`/`status`/`kybStatus`;
    `area-a05` list `total` plus summary `total24h`/`settled24h`/`failed24h`; `area-a07` list `total`
    plus summary `totalOpen`/`pendingCount`; `area-a08` `totalPending`/`byState` object/`byDomain`
    array of `{domain,count}` objects; `area-a10` list `reports[]`/`total` plus summary
    `total`/`drafts`; `area-a11` nested `summary.total`; `area-a15` `effectiveAuthorities`;
    `area-a16` nested `status.email.enabled`/`status.email.configured`/`status.sms.enabled`.
  - `datalab-*`: `datalab-credentials` checks the Data Lab account's read-only client can call
    `/api/v1/admin/sandbox/overview` (the ProductClient session helper logs in; the verifier module
    itself never calls a login method) and reports `plane=SANDBOX`, `fakeRails.ok=true`;
    `datalab-case-a-ready`
    uses the session's `lastPreparedLinkKey`; when none exists return `BLOCKED` with exact reason
    `No prepared link from prepare-case-a exists in this session.` and fixHint
    `Run Data Lab prepare-case-a first or press Check now on Case A with a fresh sbx_ link.`
    (data/verifiers.md); otherwise require pay summary `status == "PENDING"` (not a use-count
    check), `env == "SANDBOX"`, `amount == "125.0000"`, `currency == "LYD"`, `visibleRails[].code`
    includes `edfali`, and the timeout scenario; `datalab-case-b-ready`
    matches `case-b-lookup` plus operator auth/me and merchant payments first-row
    `merchantId == "10be6c18-d37b-747e-8889-0000000000e2"`; `datalab-case-b-ready` observed lines
    and evidence summaries must not contain the substrings `triggerReason`, `reviewerNotes`,
    `amount`, `severity`, or `AML_RULE:` (or the corresponding key spellings with underscores or
    lowercase) because the Data Lab result and its log embed this verification and gate-03 scans
    the raw response and log rows.
- `uat-studio/server/routes/verify.ts` — imports `createReadOnlyClients` from
  `../product-client.ts` and calls `createReadOnlyClients({ readOnly: true })` to build
  `ctx.clients = { verifier, datalab, operator, caseBOwner }` (no `new ProductClient`, no login
  call, no `request(`, no `fetch(`, no DB/filesystem access in this file); then
  `POST /api/verify/:checkId` (session + CSRF; body max 8 KiB; accept only `{}` or
  `{"params":{...}}`; only allowlisted keys per checkId; reject others with 400
  `INVALID_PARAMS`); writes a redacted `uat_verification_logs` row through the store; returns
  result JSON 200. `GET /api/verify/catalog` (session) returns
  `{checks:[{checkId, expected:[...]}]}` from `VERIFIER_SPECS`.
- `uat-studio/test/l5-verifiers.test.ts` — unit tests with a local Bun stub server for: result
  shape with non-empty observed/expected/evidence for every one of the 40 ids; `expected[]` equals
  `VERIFIER_SPECS`; evidence targets start with `/api/v1/admin/` or `/api/v1/merchant/` or
  `/api/v1/pay/` or the configured portal origin; status mapping; redaction (token/secret never
  appears; `AML_RULE:` and reviewer note text never appear); unknown checkId 404
  `VERIFIER_NOT_FOUND`; disallowed param 400 `INVALID_PARAMS`; top-level param 400
  `INVALID_PARAMS`; missing required param 200 FAILED exact reason **for every check that has a
  required param** (iterate `VERIFIER_SPECS`: for each `requiredParams` entry, call with the other
  required params present and that one absent; expect `reason: "Missing required parameter: <name>."`
  and the exact fixHint) and absent optional params accepted (e.g. `case-a-initiate` without
  `reference`, `case-a-ready` without `linkKey`); `VERIFYING` maps FAILED with
  exact poll-race reason; `a13-limits` always NOT_VERIFIED with exact reason; operator-denied
  fails if any AML call is 200; `createReadOnlyClients({ readOnly: true })` returns all four
  clients and **through the verifier context** every write helper (`adminPost`/`merchantPost`/
  `checkoutPost`/`operatorPost` or write-capable `request`) on each of the four clients rejects
  with `READ_ONLY_VIOLATION` before any HTTP request reaches the stub (also
  `ProductClient({ readOnly: true, ... }).adminPost` rejects with `READ_ONLY_VIOLATION`), while
  `edgeGet("admin", "/api/v1/admin/aml/cases/x")` on the caseBOwner client uses the merchant
  token to the admin base and returns the stub's 401 `AUTH_INVALID`/404 `NOT_FOUND` as
  `ProductResponse` without throwing, and `edgeGet` rejects traversal/non-`/api/v1/` paths;
  `case-a-healthy-scenario` passes on healthy stub (submitFailWeight 40,
  timeoutHangWeight 14) and fails on timeout stub; `area-a03-merchants` stub uses the live
  wrapper `{summary:{total,byStatus}}` (a `{total}`-only wrapper fails); `area-a08-approvals` stub
  uses `byDomain` array `[{domain,count}]` (object-shaped `byDomain` fails); `a13-backup-overview`
  stub missing `wal` fields fails instead of `?? 0`; Case A attempt-detail stub with blank
  `attempt.status` fails; `case-a-replay` stub with `successCount:0` or unfiltered linkId list
  fails.
**Must NOT touch:** product code (product fixes are separate WPs), deploy except the WP-03 deploy
command, UAT screens; verifiers must never issue POST/PUT/PATCH/DELETE product requests.
**Gate commands:**
```bash
cd /home/salem/payment-gateway-monolith
bash design/16-uat-redesign/build/gates/gate-11-verifier-contract.sh   # static + unit tests
# Deploy the rebuilt UAT bundle on the local test server (after WP-03):
cd uat-studio && bun run build && cd ..
./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose
bash design/16-uat-redesign/build/gates/gate-03-datalab-live.sh        # PASS: Data Lab + verifier subset
# gate-04 live runs after WP-05..WP-08 + WP-17 are deployed (WP-17 completion / WP-16):
bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh
```
`gate-04` expects PASS for every listed verifier, including the real full Case A Actions 1–7 run
(initiate, confirm timeout, no-charge, healthy baseline, bank approve, status/return inquiry,
resolved, replay, with attempt.status/attemptGroup.successCount/linkId filter assertions) and
Healthy-baseline PASS after reset. **Browser steps:** on `/case-a` press `Check now` with link key
→ PASS; on `/areas/A13` press Check now → vault/backup PASS and limits NOT VERIFIED; on `/case-b`
after fixes → reviewer/operator/merchant checks PASS; on `/areas/A01` → PASS.
**Evidence:** gate-04 full JSON output (redacted), gate-11 and gate-03 output.
**Stop and ask:** any product endpoint missing from routes-policy or responding 404; any response
field name not matching `data/verifiers.md` — record exact response in `questions.md` and stop
that verifier rather than weakening it.
