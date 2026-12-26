# WP-02 — Data Lab server actions (server-side sessions, real preflight, redaction)

**Goal:** implement the three Data Lab actions and their preflight/log API against real product
HTTP APIs, with no browser secrets, no CLI/cargo, no SQL, no arbitrary targets, and honest
preflight that fails when a prerequisite is missing.

**Requirements / coverage:** R7, I4, I3; C-11, C-41, C-42, C-57, C-58. **Depends on:** WP-01.

**Read first:** `build/screens/08-data-lab.md` (API contract + exact copy);
`build/data/expected-states.md`; `build/data/verifiers.md`;
`backend-rs/bins/admin-edge/src/{sandbox,dispatch}.rs`;
`core-rs/src/routes/sandbox/{writes,admin,support,fake_rails}.rs`;
`core-rs/src/routes/admin_aml.rs`; `core-rs/src/routes/merchant/commerce.rs`.

**Create:**
- `uat-studio/server/credentials.ts` — `readSecret(name: string): string | null`. Lookup order is
  exactly: (1) if `process.env.CREDENTIALS_DIRECTORY` is set, read the file
  `<CREDENTIALS_DIRECTORY>/<name>` where `<name>` is the exact uppercase env key (systemd
  `LoadCredential=UAT_DATA_LAB_PASSWORD:...` creates `$CREDENTIALS_DIRECTORY/UAT_DATA_LAB_PASSWORD`);
  (2) else/if unreadable, read `process.env[name]`; if that value is an absolute path to an
  existing file, read that file; otherwise use the value as the secret. Trim one trailing `\n` or
  `\r\n`. Return `null` when absent/empty. Never log values. **Fixed identities — exactly four
  fixture accounts and four password keys (same four as WP-03; no `admin`/`merchant` identities and
  no `UAT_ADMIN_PASSWORD`/`UAT_MERCHANT_PASSWORD` credential keys):**
  | identity | email env / default | password credential key | login edge | ProductClient use |
  |---|---|---|---|---|
  | `"verifier"` | `UAT_VERIFIER_EMAIL` / `uat.verifier@pg.dev` | `UAT_VERIFIER_PASSWORD` (`/etc/pg/credentials/pg-uat-studio/uat_verifier_password`) | admin | read-only verifier GETs |
  | `"datalab"` | `UAT_DATA_LAB_EMAIL` / `uat.datalab@pg.dev` | `UAT_DATA_LAB_PASSWORD` (`/etc/pg/credentials/pg-uat-studio/uat_data_lab_password`) | admin | writable Data Lab admin actions (and read-only in verifier context) |
  | `"operator"` | `UAT_OPERATOR_EMAIL` / `uat.operator@pg.dev` | `UAT_OPERATOR_PASSWORD` (`/etc/pg/credentials/pg-uat-studio/uat_operator_password`) | admin | operator identity checks only |
  | `"caseBOwner"` | `UAT_CASE_B_OWNER_EMAIL` / `uat.caseb.owner@uat.local` | `UAT_CASE_B_OWNER_PASSWORD` (`/etc/pg/credentials/pg-uat-studio/uat_case_b_owner_password`) | merchant | Case B owning-merchant reads |
  Deployment reconciliation: WP-03 resolves each effective password per key (explicit `UAT_*_PASSWORD`
  override else `DEV_PASSWORD` in non-production) and uploads the resolved value into the matching
  one of the same four `LoadCredential` files; the UAT process reads only these four keys via
  `readSecret`, never `DEV_PASSWORD`, and there is no fifth credential/account. All four keys are
  required for their identity; a missing key is reported by name only (never value).
  Target bases:
  `UAT_ADMIN_API` default `http://127.0.0.1:4101`, `UAT_MERCHANT_API` default
  `http://127.0.0.1:4102`, `UAT_CHECKOUT_API` default `http://127.0.0.1:4103`, public
  `UAT_PUBLIC_CHECKOUT_URL` default `http://127.0.0.1:8083`, portal bases for area-a17/area-a18:
  `UAT_ADMIN_PORTAL_URL` default `http://127.0.0.1:8080`, `UAT_MERCHANT_PORTAL_URL` default
  `http://127.0.0.1:8085`, `UAT_CHECKOUT_PORTAL_URL` default `http://127.0.0.1:8083`,
  `UAT_FAKE_RAILS_PORTAL_URL` default `https://127.0.0.1:8447`, `UAT_LAB_MERCHANT_ID` default
  `0192f6a0-1111-7111-8111-111111111111`. `assertNoSecretsInText(text: string): void` used by tests.
- `uat-studio/server/product-client.ts` — `class ProductClient` holding in-memory sessions only
  (never written to SQLite/logs) and exporting `ProductClient`, `ProductResponse`,
  `VerifierClients`, `createReadOnlyClients`. The `identity` type is exactly
  `"verifier" | "datalab" | "operator" | "caseBOwner"` (no `admin` or `merchant` identity values;
  constructor rejects any other identity at runtime). Each client is constructed with
  `new ProductClient({ identity, readOnly?: boolean })` (default `readOnly: false` for the writable
  Data Lab client; verifiers always pass `readOnly: true`); its own session token is obtained lazily
  inside this module from `credentials.ts` (fixed email + password from the identity table),
  cached in memory with timestamp (never returned to callers), and attached as
  `Authorization: Bearer` only to that client's own requests. Login is
  `POST /api/v1/{admin,merchant}/auth/login` (`identity: "caseBOwner"` uses merchant; the other
  three use admin) body `{"identifier":email,"password":password_redacted}`
  (actual password from credential lookup); parse `data?.token ?? token`; `mfaRequired:true` is
  error code `MFA_REQUIRED`; a 401 response clears the cached token and retries once after fresh
  login. `request(plane, method, fullPath, opts?: { body?: unknown; headers?: Record<string,string> })`
  is a **private module function/method** (never exported and never called outside
  `product-client.ts`): `plane` is `"admin" | "merchant" | "checkout"` (fixed bases `UAT_ADMIN_API`,
  `UAT_MERCHANT_API`, `UAT_CHECKOUT_API`); `fullPath` must start `/api/v1/`, contain no `://`, `..`,
  `/internal/` or control characters (otherwise reject before any network call); it is used
  verbatim (never re-prefixed) and the owning client's identity token is used for the target edge —
  callers cannot pass a token or base. `request` uses `AbortSignal.timeout(20_000)`,
  `redirect:"manual"`, JSON parse and returns `ProductResponse = { ok: boolean; status: number;
  body: any; code?: string; message?: string }` for any HTTP response (`ok` = 2xx, `status` =
  HTTP status, `code` = `body.error?.code ?? body.code ?? HTTP_<status>`, `message` redacted);
  transport/timeout/redirect/validation failures return `{ok:false, status:0, body:null, code,
  message}`. In read-only mode `request` checks the method **first** and for any method other than
  `GET`/`HEAD` returns/throws error code `READ_ONLY_VIOLATION` before any login, fetch, body send or
  state change; all write helpers below route through `request` and are therefore blocked in
  read-only mode. Data Lab actions use one writable `datalab` client constructed in
  `datalab/preflight.ts`/`datalab/actions.ts` as `new ProductClient({ identity: "datalab" })`
  (never `readOnly:true`) for the admin-edge reset/seed/preset/scenario/overview calls; `find-case-b`
  and all verifier execution use `createReadOnlyClients({ readOnly: true })` even inside Data Lab.
  Public helper surface (each uses the client's own identity token and fixed plane bases; every
  `ProductClient` instance exposes all helpers, with `readOnly` blocking non-GET):
  - `adminGet(path)`, `adminPost(path, body)` — prefix `/api/v1/admin` on the admin base;
  - `merchantGet(path)`, `merchantPost(path, body)` — prefix `/api/v1/merchant` on the merchant base;
  - `checkoutGet(path)` — prefix `/api/v1` on the checkout base;
  - `operatorGet(path)` — method on every `ProductClient` instance, alias for `adminGet(path)`
    (`GET` `/api/v1/admin` + path using that instance's own identity token); the verifier calls it
    on the operator client (`ctx.clients.operator.operatorGet("/auth/me")`);
  - `edgeGet(plane, fullPath)` — **cross-edge read helper** on every client instance (also
    `caseBOwner`): sends `GET` to the fixed configured base for `plane` (`"admin" | "merchant" |
    "checkout"`) at the exact full edge path `fullPath` (must start `/api/v1/`; same traversal
    validation as `request`) with the owning client's own identity token; never accepts a token or
    base override; returns `ProductResponse` including 401/404 so negative cross-edge assertions
    work without any token accessor. Example: `caseBOwner.edgeGet("admin",
    "/api/v1/admin/aml/cases/<id>")` sends the merchant token to the admin edge; `caseBOwner.edgeGet("merchant",
    "/api/v1/admin/aml/cases/<id>")` sends the merchant token to the merchant edge.
  - `publicGet(url, opts?: {allowLoopbackSelfSigned?: boolean})` — method on every
    `ProductClient` instance (so `ctx.clients.verifier.publicGet(...)` is valid; there is no
    container-level method): GET only, fixed configured portal origins only (`UAT_ADMIN_PORTAL_URL`,
    `UAT_MERCHANT_PORTAL_URL`, `UAT_CHECKOUT_PORTAL_URL`, `UAT_FAKE_RAILS_PORTAL_URL`),
    `redirect:"manual"`, `AbortSignal.timeout(20_000)`; `allowLoopbackSelfSigned` is honored only
    for loopback `https://127.0.0.1:8447` using Bun `fetch(url, { tls: { rejectUnauthorized: false } })`;
    never accept a browser-supplied URL. `publicGet` is blocked only when `url` is outside those
    origins.
  Never use core `/internal/...` paths. Export `createReadOnlyClients(options: { readOnly: true }): VerifierClients`
  from `product-client.ts`: `VerifierClients` is the container `{ verifier, datalab, operator,
  caseBOwner }`; the factory constructs every one of the four with an explicit literal
  `new ProductClient({ readOnly: true, identity: "verifier" | "datalab" | "operator" | "caseBOwner", ... })`
  (four construction calls, each `readOnly: true`, one per fixed identity; lazy login stays inside
  this module). Verifier modules and `routes/verify.ts` must call only the read-only GET helpers
  (`adminGet`/`merchantGet`/`checkoutGet`/`operatorGet`/`edgeGet`/`publicGet`) on
  `ctx.clients.<identity>`, must not call `request`, any write/login method, or construct clients.
  Every upstream error surfaces as `{ok:false, status, code, message}` with `code` the upstream
  `error.code ?? HTTP_<status>` (transport errors `HTTP_0`, or `READ_ONLY_VIOLATION`) and message
  redacted. Never follow redirects. Never accept base URLs from request bodies.
- `uat-studio/server/datalab/catalog.ts` — `DATA_LAB_ACTIONS` exact metadata (ids, titles, planes,
  risk, confirmPhrase, description, replaces[] as in `screens/08-data-lab.md`): `prepare-case-a`
  (`PREPARE CASE A`), `reset-case-a` (`RESET CASE A`), `find-case-b` (null). Export `getAction(id)`.
- `uat-studio/server/datalab/preflight.ts` — `preflightAction(actionId, sessionId): Promise<{actionId, ok, checks, checkedAt}>`
  plus `recordPreflight(sessionId, actionId, result)` in memory. Cache is **per browser session
  and action** (`Map<sessionId, Map<actionId,{bootId,ok,at}>>`; `bootId = crypto.randomUUID()` at
  server start; entries expire after 10 minutes). Checks exactly (codes and labels as in
  `screens/08-data-lab.md`):
  - **Canonical failure `detail` strings (single source; `screens/08` authors the same templates
    and the card renders `detail` verbatim — there is no separate `fix` field and no client-side
    mapping):**
    - missing credential: `Missing server credential: <KEY> (systemd LoadCredential <lower_file>). Ask the operator to redeploy the UAT service with the credential.` Example: `Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential.`
    - admin login failure: `Admin login failed for <email> (HTTP <status> <code>). Check the credential value and that the Admin edge is reachable on <host:port>.` Example: `Admin login failed for uat.datalab@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on 127.0.0.1:4101.` `<status>` is the HTTP status (0 on transport failure) and `<code>` is `ProductResponse.code`; `<host:port>` is `UAT_ADMIN_API` without scheme/path (default `127.0.0.1:4101`).
    - merchant login failure: `Merchant login failed for <email> (HTTP <status> <code>). Check the credential value and that the Merchant edge is reachable on <host:port>.` Example: `Merchant login failed for uat.caseb.owner@uat.local (HTTP 401 AUTH_INVALID). Check the credential value and that the Merchant edge is reachable on 127.0.0.1:4102.` `<host:port>` is `UAT_MERCHANT_API` without scheme/path (default `127.0.0.1:4102`).
    - wrong plane: `The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.`
    - Fake Rails unreachable: `The Sandbox overview reports fakeRails.ok=false: <reason>. Check pg-fake-rails-back service.` (`<reason>` is the overview `fakeRails.message` when non-empty, otherwise `blocked`).
    - API contract probe: `The Sandbox scenarios API check failed: <reason>. Check the Sandbox control endpoints and press Preflight again.` (When the prerequisite credential/login itself failed, use that missing-credential/login detail instead, matching the gate-09 mocked negative.)
    - find-case-b account/case failures: use the exact authored lines `Check failed — missing account: <email>. Ask the operator to run core-rs admin seed-uat.`, `The seed has no confidential open case. Report this to the operator; Data Lab does not create one.`, `Check failed — uat.operator@pg.dev does not have the OPERATOR role and 8-key authority set. Ask the operator to run core-rs admin seed-uat.`, and `Check failed — uat.caseb.owner@uat.local is not bound to the canonical Case B merchant. Ask the operator to run core-rs admin seed-uat.`
    For `find-case-b` `CREDENTIALS_PRESENT` when more than one of its three keys is absent, emit the canonical missing-credential sentence for each absent key in the fixed order `UAT_VERIFIER_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_CASE_B_OWNER_PASSWORD`, joined by a single space.
  - `prepare-case-a` and `reset-case-a` each have exactly five checks: `CREDENTIALS_PRESENT`
    (required env/credential exists; detail names only the key when missing using the canonical
    missing-credential detail above), `ADMIN_LOGIN` for `uat.datalab@pg.dev` (failure uses the
    canonical admin-login detail above),
    `SANDBOX_PLANE` via `GET /api/v1/admin/sandbox/overview` on admin edge → `plane === "SANDBOX"`
    (detail on failure exact wrong-plane sentence above),
    `FAKE_RAILS_REACHABLE` via overview `fakeRails.ok === true` (detail on failure exact
    Fake-Rails sentence above),
    `API_CONTRACT` read-only probe: `GET /api/v1/admin/sandbox/fake-rails/scenarios` returns 200 and
    `scenarios[]` contains an entry with `railCode === "edfali"`.
  - `find-case-b` has exactly four codes: `CREDENTIALS_PRESENT` (for the verifier, operator
    and Case B owner passwords; detail names only missing keys using the canonical
    missing-credential sentences above),
    `AML_READ` = verifier login succeeds and the canonical case is found deterministically: first
    `GET /api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=50`; accept the row only when
    `id === "10be6c18-d37b-747e-8889-000000021565"`, `caseRef === "AML-00021565"`,
    `confidential === true` and `merchantName === "زينب الغرياني للمواد الغذائية - مصراتة"`;
    if search returns 0 rows before WP-05, paginate all pages
    `GET /api/v1/admin/aml/cases?page=<n>&pageSize=200` (default order `createdAt DESC`) from
    page 1 until `n*200 >= total` and select the exact canonical id/ref (never an arbitrary row);
    `OPERATOR_ACCOUNT` = operator login succeeds and `GET /api/v1/admin/auth/me` returns
    `principal.role === "OPERATOR"` and `principal.authorities` is the exact 8-key OPERATOR list
    with no key starting `aml:`, no `aml.read_confidential`, no `*`;
    `MERCHANT_ACCOUNT` = Case B owner login succeeds and
    `GET /api/v1/merchant/payments?page=1&pageSize=1` returns 200 with
    `payments[0].merchantId === "10be6c18-d37b-747e-8889-0000000000e2"`.
    Every check failure uses the canonical failure detail strings listed above (admin login
    failure uses the admin-login detail, merchant login failure uses the merchant-login detail,
    missing credential uses the canonical missing-credential sentence, account/case failures use
    the exact authored `Check failed — ...` / `The seed has no confidential open case...` lines).
  Preflight never mutates product data and never writes a product write.
- `uat-studio/server/datalab/actions.ts` — `runAction(actionId, confirmPhrase, sessionId): Promise<RunResult>`.
  Exact behaviour:
  - Common gate before any product call: look up the **current session's** cached preflight for
    actionId with the current `bootId` and age < 10 min; missing/expired → HTTP 400
    `{code:"PREFLIGHT_REQUIRED", message:"Run this action's preflight first."}`; cached with
    `ok:false` → HTTP 409 `{code:"PREFLIGHT_FAILED", message:"Fix the failed preflight check and run preflight again."}`.
    For mutating actions also require `confirmPhrase === action.confirmPhrase` (no trim/case
    folding; exact string) else HTTP 400 `{code:"CONFIRMATION_REQUIRED", message:"Type the exact confirmation phrase."}`.
    `confirmPhrase` is never forwarded to any product endpoint as a boolean or string.
  - **prepare-case-a**: steps in order with action step names:
    1. `reset` → `POST {admin}/api/v1/admin/sandbox/reset` body
       `{"merchantId":"<UAT_LAB_MERCHANT_ID>","confirm":"RESET","checklist":["MERCHANT_SCOPE_VERIFIED","LIVE_ISOLATION_CONFIRMED","RESET_IMPACT_ACKNOWLEDGED","AUTHORITY_CONFIRMED"]}`.
       The admin edge validates `merchantId`/`confirm`/`checklist`, moves `merchantId` to the query
       and forwards `confirm` + `checklist`; the core endpoint answers 200
       `{ok,merchantId,attempts,applications,links,disputes,storageObjectsPurged,storageLocksReleased,storageBlobsTrashed,storageCleanupSkipped,fakeCustomerAccountsRemoved,message}`.
       There is **no 404 missing-envelope branch**: a 404 is a real failure (record step `reset`).
    2. `seed` → `POST {admin}/api/v1/admin/sandbox/merchants/<id>/seed` body `{}` → expect 201
       `{ok,walletId,applicationId,linkKey,linkKeys,checkoutUrl,checkoutUrls,testToken,testTokenWarning}`.
       Read `linkKey`/`linkKeys`; the first `linkKey` must start `sbx_`. Drop `testToken` and
       `testTokenWarning` immediately before any result/log/return; never include either key or value.
    3. `preset` → `POST {admin}/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm`
       body `{}` → expect 200.
    4. `readiness` → `GET {checkout}/api/v1/pay/<linkKey>` → expect 200 with `env==="SANDBOX"`,
       `status==="PENDING"`, `amount==="125.0000"`, `currency==="LYD"`, `testMode===true`,
       `visibleRails[].code` includes `edfali`; `GET {admin}/api/v1/admin/sandbox/fake-rails/scenarios`
       → find `scenarios[]` entry `railCode==="edfali"` with `overallFailureChancePercent===100`,
       `phaseBreakdown.submitFailWeight===100`,
       `failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL===100`; `GET {admin}/api/v1/admin/sandbox/merchants/<id>/overview`
       → `counts.wallets===1`, `counts.applications===1`, `counts.links===3`, `counts.attempts===0`.
    5. `verify` → run the same read-only code as `case-a-ready` with the returned `linkKey`; build
       `verification: VerificationResult`; `ready = verification.status === "PASSED"`.
    Result object exactly:
    `{linkKey, checkoutUrl: "<UAT_PUBLIC_CHECKOUT_URL>/pay/<linkKey>", amount:"125.0000", currency:"LYD", rail:"edfali", merchantId, workspace:{wallets:<counts.wallets>,applications:<counts.applications>,links:<counts.links>,payments:<counts.attempts>}, scenario:{preset:"timeout_on_confirm", overallFailureChancePercent:<live 100>, submitFailWeight:<live 100>, timeoutHangWeight:<live 100>}, ready:<boolean>, verification}`.
    `didForYou` exactly:
    1. `Reset the fixed Sandbox lab merchant workspace and seeded a fresh 125.0000 LYD payment link.`
    2. `Applied timeout_on_confirm to edfali on the Sandbox plane.`
    3. `Returned the link key and rail so the shared ready check can prove both facts.`
    Persist `lastPreparedLinkKey` in memory keyed by session; replacing any old value.
  - **reset-case-a**: require preflight + `confirmPhrase==="RESET CASE A"`. Steps `reset` (same
    reset call/body as above; expect 200; if 404 this is a real failure, not success) then `preset`
    → `POST {admin}/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy` body `{}`;
    read scenarios again and require `railCode==="edfali"` with `enabled===true`,
    `overallFailureChancePercent===0`, `phaseBreakdown.submitFailWeight===40`,
    `failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL===14`; run `case-a-healthy-scenario` as
    `verification`; `ready = verification.status === "PASSED"`. Clear this session's
    `lastPreparedLinkKey`. Result object exactly:
    `{reset:{links:<reset.links>,applications:<reset.applications>,attempts:<reset.attempts>,disputes:<reset.disputes>}, scenario:{preset:"healthy", overallFailureChancePercent:0, submitFailWeight:40, timeoutHangWeight:14}, ready:<boolean>, verification}`;
    `didForYou` exactly:
    1. `Reset the fixed Sandbox lab merchant workspace.`
    2. `Restored Edfali to Healthy baseline on the Sandbox plane.`
    Never call seed.
  - **find-case-b**: require preflight (found `CREDENTIALS_PRESENT, AML_READ, OPERATOR_ACCOUNT, MERCHANT_ACCOUNT`); no
    confirmation phrase. Read-only verifier session canonical lookup: first
    `GET /api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=50`; if search returns the
    canonical row use it; if 0 rows before WP-05 paginate `GET /api/v1/admin/aml/cases?page=<n>&pageSize=200`
    over all pages until found (never depend on page 1 of 50). Pick only the exact canonical row
    where `id === "10be6c18-d37b-747e-8889-000000021565"` AND
    `caseRef === "AML-00021565"`; require `confidential===true`, `status` in
    `OPEN,IN_REVIEW,PENDING_CHECKER`, `subjectType==="PAYMENT_ATTEMPT"`, non-empty `subjectId`,
    `subjectReference` matching `/^PA-/`, and `merchantName==="زينب الغرياني للمواد الغذائية - مصراتة"`.
    Do not pick an arbitrary first confidential row. If absent or mismatched return
    `{ok:false,error:{step:"lookup",code:"NO_CONFIDENTIAL_CASE",message:"The seed has no confidential open case AML-00021565 on this plane."}}`
    HTTP 200. From the matched row derive `caseId`, `caseRef`, `subjectReference` (row field; if empty
    call `GET /api/v1/admin/aml/cases/<id>` and read `case.subjectReference`), `merchantEmail` =
    the canonical fixture email `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` only
    when the row matched the canonical id/ref/merchantName above (the detail response has no
    merchant contact object; never invent one). Run `datalab-case-b-ready` as `verification`;
    `ready = verification.status === "PASSED"`. Return result object exactly:
    `{caseId, caseRef, subjectReference, merchantEmail, confidential:true, allowedRole:["COMPLIANCE","MLRO"], deniedRole:"OPERATOR", accounts:{operator:"uat.operator@pg.dev", merchantOwner:"uat.caseb.owner@uat.local"}, verification}`.
    Never include `triggerReason`, `reviewerNotes`, `trigger_reason`, `reviewer_notes`, `subjectName`,
    `amount`, `evidence`, `severity`, or the case narrative. `didForYou` exactly:
    1. `Found one seeded confidential open AML case and returned only its non-confidential identifiers.`
    2. `Confirmed the owning merchant account and the non-AML OPERATOR account exist.`
    3. `Pre-filled the reviewer, operator and merchant comparisons for the shared ready check.`
  - Every run returns `logId` and writes `uat_action_logs` with redacted JSON (`redactValue`) and a
    short human `summary` (for prepare: `prepared Sandbox link sbx_… for edfali timeout_on_confirm`;
    never `testToken`, `testTokenWarning`, or a password). On failure log `ok=0`, store only
    step/code/message redacted. Return `{actionId, ok, result?, didForYou, error?, verification, logId}`.
- `uat-studio/server/routes/datalab.ts` — registers `GET /api/datalab/actions`,
  `POST /api/datalab/actions/:id/preflight` (body max 1 KiB, ignored empty `{}`),
  `POST /api/datalab/actions/:id/run` (body max 4 KiB, `{confirmPhrase?:string}`),
  `GET /api/datalab/logs?limit=25` (clamp 1..100); all require session; unsafe routes require CSRF.
  `POST run` returns HTTP 200 for action result success/failure; 400 for
  `CONFIRMATION_REQUIRED`/`PREFLIGHT_REQUIRED`; 409 for `PREFLIGHT_FAILED`/`PLANE_MISMATCH`; 404
  `ACTION_NOT_FOUND` for any id not in the exact three. Unknown body keys → 400 `INVALID_REQUEST`.
**Wire** routes in `uat-studio/server/index.ts`.
**Create tests:** `uat-studio/test/l5-datalab.test.ts` — starts a local Bun HTTP stub that emulates
only the product endpoints used (admin/merchant login, auth/me, sandbox overview,
merchants/<id>/overview, seed, reset, scenarios, checkout pay, AML cases, merchant payments) and
asserts: the only identities accepted are `verifier`/`datalab`/`operator`/`caseBOwner`; `datalab`
logs in as `uat.datalab@pg.dev` with `UAT_DATA_LAB_PASSWORD` and its writable client reaches admin
edge reset/seed/preset; `caseBOwner` logs in at the merchant edge as `uat.caseb.owner@uat.local`
with `UAT_CASE_B_OWNER_PASSWORD`; `verifier`/`operator` use their own `uat.verifier@pg.dev` /
`uat.operator@pg.dev` passwords on the admin edge; a missing credential names only the key;
`createReadOnlyClients` writes reject with `READ_ONLY_VIOLATION`; preflight returns `ok:false` with
the exact canonical missing-credential detail above when a credential env is absent (full sentence
ending `Ask the operator to redeploy the UAT service with the credential.`), admin login failure
returns the exact canonical admin-login detail above (with `(HTTP <status> <code>)` and default
edge `127.0.0.1:4101`), wrong plane (`plane: LIVE`)
makes preflight `ok:false` and a run returns 409 `PREFLIGHT_FAILED`; Fake Rails `ok:false` fails
`FAKE_RAILS_REACHABLE` and disables Run; run before any preflight returns 400 `PREFLIGHT_REQUIRED`;
a passing preflight in session A does NOT authorize session B (400 `PREFLIGHT_REQUIRED`);
confirmation phrase exact and required; reset no longer has a 404 branch (a 404 fails the action);
reset+seed+preset+overview request order and bodies; workspace counts read from overview; testToken
never appears in response or stored SQLite row (`select result,summary from uat_action_logs`);
`find-case-b` selects only the canonical case (search path and full-pagination fallback with >50
cases where page 1 of 50 lacks the row) and output keys exactly the allowed set
(`caseId,caseRef,subjectReference,merchantEmail,confidential,allowedRole,deniedRole,accounts,verification`)
with no confidential strings; upstream 500 maps to `{ok:false,error:{step,code,message}}`; no
request goes to any host other than configured bases; `lastPreparedLinkKey` cleared on reset.
**Must NOT touch:** product code, deploy, `build/**`; no SQL execution; no `dataControl.ts` edits
(it stays unused until WP-13); no old action ids.
**Gate commands:**
```bash
cd /home/salem/payment-gateway-monolith && (cd uat-studio && bun test test/l5-datalab.test.ts && bunx --bun tsc --noEmit)
# live gate-03 runs only after WP-04 adds the verifier routes and the rebuilt UAT bundle is deployed:
#   cd uat-studio && bun run build, then the WP-04 deploy step, then:
bash design/16-uat-redesign/build/gates/gate-03-datalab-live.sh
```
Expected after WP-04 deployment: live gate prints `PASS preflight`, `PASS prepare-case-a (link sbx_…)`,
`PASS ready verifier`, `PASS find-case-b (non-confidential keys only)`, `PASS logs redacted`,
`PASS reset confirmation`. **Browser steps:** `/data-lab` shows exactly 3 cards; open
prepare-case-a, Preflight shows 5 green checks; Run disabled until phrase; Run shows result card
with link key, verification block and didForYou; log table has no token.
**Evidence:** paste test output + live gate output in tracker; SQLite redaction query output.
**Stop and ask:** if the real reset/seed response shape differs from the documented fields, or if
`/api/v1/admin/aml/cases` row lacks `subjectReference` and no read-only lookup can derive it
without new product code; record in `questions.md` and stop that action.
