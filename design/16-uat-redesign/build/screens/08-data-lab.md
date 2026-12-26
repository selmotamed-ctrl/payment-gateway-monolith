# Screen 08 — Data Lab (`/data-lab`, `/data-lab/actions/*`)

**Purpose:** server-side preparation only. Every mutation runs on the UAT server with
server-held product sessions and fixed targets; the browser never receives a password, token,
database URL or arbitrary target. Data Lab never starts, confirms, approves, replays or resolves
the behaviour under test, never signs the tester in, and never stores a pass verdict.

Global banner on every Data Lab page: `Preparation only — Data Lab never performs the behaviour under test.`
Secondary line: `All actions run on this test server only. Secrets stay on the server; values shown here are redacted.`

## `/data-lab` — Data Lab — preparation only

H1: `Data Lab — preparation only`
Intro: `Data Lab replaces the preparation steps of a case, nothing else. You still perform every behaviour step by hand in the real portals.`

### Readiness panel

Heading: `Readiness`
Three rows, each with label, status badge, `Check now` button, observed lines:
1. `Data Lab credentials and Sandbox plane` → verifier `datalab-credentials`.
2. `Case A preparation is ready` → verifier `datalab-case-a-ready` (reads the last prepared link; shows `Not run yet` if none).
3. `Case B lookup and accounts are ready` → verifier `datalab-case-b-ready`.
When a verifier is `BLOCKED`, the reason names the missing environment key (never its value) or the failing product endpoint. When `PASSED`, show the shared pass block.

### Action list (exactly three actions — no others exist)

| Action | Link | Plane | Mutates? | Risk | Confirmation phrase | Replaces |
|---|---|---|---|---|---|---|
| **Prepare timeout-on-confirm Sandbox payment** | `/data-lab/actions/prepare-case-a` | Sandbox | Yes (lab workspace only) | Moderate | `PREPARE CASE A` | Case A preparation A1, A2 and A3 |
| **Reset Case A preparation** | `/data-lab/actions/reset-case-a` | Sandbox | Yes (lab workspace only) | Moderate | `RESET CASE A` | Resetting the lab Sandbox workspace and Edfali to Healthy baseline |
| **Find one confidential AML case** | `/data-lab/actions/find-case-b` | Live (read-only) | No | Read-only | none | Case B case/account lookup |

Each card shows: title, one-line purpose, plane badge (`Sandbox` or `Live (read-only)`), `Mutates preparation data` or `Read-only`, link `Open action`.

### Execution log

Heading: `Recent Data Lab actions`
Columns: `Time (UTC)`, `Action`, `Result`, `Duration`. Rows come from `GET /api/datalab/logs?limit=25`; stored output is pre-redacted. Empty state: `No Data Lab actions have run yet on this UAT server.` No token, password, test token, OTP or confidential case field is ever shown or stored. A `Clear log` control is **not** provided (logs are evidence).

### Removed old actions (always visible in a closed `Why the old Data Lab was replaced` fold)

Fold body:
> The old Data Lab had 27 actions and none worked from the deployed server with catalog defaults. CLI/cargo recipes could not run because the deployed bundle has no repository or compiler; browser-pasted JWT/DB-URL/token fields were unsafe and were removed; dry-run always reported success; several Sandbox bodies/URLs were wrong (`days` vs `count`, wrong reset path, boolean `confirm`); Fake Rails presets used non-existent names and rails; PostgreSQL resets used invalid enum values and hit foreign keys; and the action log stored a one-time `pg_test_` token. All 27 were removed. The three actions here call the real product APIs with server-side credentials and honest preflight.

### Safety footer

- `Targets are fixed on the server: the Sandbox lab merchant and its workspace for Case A; read-only product APIs for Case B. No action accepts a URL, token, SQL or merchant id from the browser.`
- `Every mutating action requires its exact typed confirmation phrase and runs only after all preflight checks pass.`
- `Stored output and logs are redacted before display and before writing to SQLite.`

## `/data-lab/actions/prepare-case-a` — Prepare timeout-on-confirm Sandbox payment

H1: `Prepare timeout-on-confirm Sandbox payment`
Badge: `Sandbox` · `Moderate` · `Preparation only`
Purpose paragraph:
> Resets the fixed Sandbox lab merchant workspace, seeds a fresh 125.0000 LYD payment link, applies `timeout_on_confirm` to Edfali on the Sandbox plane, and returns the fresh `sbx_` link key and rail. It never starts or confirms the payment.

**What this action replaces (by-hand steps):**
1. Checklist-gated Sandbox reset and demo seed for the lab merchant (same API calls as Admin **Reset sandbox** + **Seed demo workspace**).
2. Applying **Timeout on confirm** to Edfali in the Fake Rails portal (same API call as the per-rail preset).
3. Reporting the fresh link key and rail so **You are ready when** can prove both facts.

**Step 1 — Preflight**
Button: `Preflight`
On page load, before any click, render the check criteria as five rows (status `Not run yet`) with their exact codes and labels below; this is required so the page itself teaches what will be checked. After clicking `Preflight`, render the response card:
- Heading `Preflight result` (always rendered after the click, including when checks fail)
- Each check row: `✓`/`✗`, code, label, detail. Exact check labels/codes:
  - `CREDENTIALS_PRESENT` — `Data Lab service credential is present on this server`
  - `ADMIN_LOGIN` — `Data Lab admin session signs in at the Admin edge`
  - `SANDBOX_PLANE` — `Sandbox core reports plane SANDBOX`
  - `FAKE_RAILS_REACHABLE` — `Sandbox Fake Rails control answers through the core`
  - `API_CONTRACT` — `Reset, seed and preset endpoints are reachable (read-only probe)`
- If every check passes: green line `Preflight passed — ready to run.`
- If any check fails: red line `Preflight failed — Run is disabled until the failed check is fixed.` followed by the first failing check's exact `detail` line. `detail` already contains the fix sentence for that check; the card renders `detail` verbatim as a single string (there is no separate `fix` field and no client-side mapping). The `Run` button is disabled (`disabled` attribute) until a fresh preflight passes.
- Failure examples and exact `detail` lines (single canonical templates; `<…>` placeholders are filled from the live failure):
  - missing credential: `Missing server credential: <KEY> (systemd LoadCredential <lower_file>). Ask the operator to redeploy the UAT service with the credential.` — for example `Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential.`
  - admin login failure: `Admin login failed for <email> (HTTP <status> <code>). Check the credential value and that the Admin edge is reachable on <host:port>.` — for example `Admin login failed for uat.datalab@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on 127.0.0.1:4101.`
  - merchant login failure (find-case-b owner credential): `Merchant login failed for <email> (HTTP <status> <code>). Check the credential value and that the Merchant edge is reachable on <host:port>.` — for example `Merchant login failed for uat.caseb.owner@uat.local (HTTP 401 AUTH_INVALID). Check the credential value and that the Merchant edge is reachable on 127.0.0.1:4102.`
  - wrong plane: `The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.`
  - Fake Rails unreachable: `The Sandbox overview reports fakeRails.ok=false: <reason>. Check pg-fake-rails-back service.`
  - API contract probe failure: `The Sandbox scenarios API check failed: <reason>. Check the Sandbox control endpoints and press Preflight again.`

**Step 2 — Run**
- Field label: `Confirmation phrase`; hint: `Type PREPARE CASE A to enable Run.` (monospace hint).
- Button: `Run` (disabled until preflight passed and the phrase matches exactly; trimmed, case-sensitive).
- While running: `Preparing the Sandbox workspace and Edfali scenario…`
- Result card on success (all values redacted except link key/rail/amount/status):
  - Heading: `Preparation complete`
  - Lines:
    - `Link key: ‹sbx_…›` with `Copy` button (copies the key only).
    - `Checkout URL: http://127.0.0.1:8083/pay/‹key›` with `Copy` button.
    - `Amount: 125.0000 LYD`
    - `Rail: edfali (Edfali)`
    - `Plane: Sandbox`
    - `Scenario: timeout_on_confirm active (overallFailureChancePercent 100, submit fail weight 100, TIMEOUT_HANG_ABOVE_STEP_TTL 100)`
    - `Sandbox merchant id: ‹uuid›`
    - `Workspace: 1 wallet, 1 application, 3 payment links, 0 payments`
  - Exact list heading `Data Lab just did these for you:` and items:
    1. `Reset the fixed Sandbox lab merchant workspace and seeded a fresh 125.0000 LYD payment link.`
    2. `Applied timeout_on_confirm to edfali on the Sandbox plane.`
    3. `Returned the link key and rail so the shared ready check can prove both facts.`
  - The card never shows the one-time `testToken`; that field is dropped/redacted server-side before logging and is not returned to the browser.
- Result on failure: heading `Preparation failed`; red line `Nothing was marked ready. Read the failed step and fix it before trying again.`; lines showing the step name (`reset`, `seed`, `preset`, `readiness`) and the upstream HTTP status/code/message with secrets redacted; a `Retry preflight` button.
- After success: button/link `Open Case A preparation` → `/case-a#prep`, and `Check status` → verifier `datalab-case-a-ready`.

**How status is decided:** after the action completes, the server immediately calls the same read-only checks as `case-a-ready` and returns `ready: true/false` with observed facts; the page shows the read-only verifier block, not a client guess.

## `/data-lab/actions/reset-case-a` — Reset Case A preparation

H1: `Reset Case A preparation`
Badge: `Sandbox` · `Moderate`
Purpose: `Resets the fixed Sandbox lab merchant workspace (deletes its sandbox wallets, applications, links, payments and test accounts; retains Sandbox journal/GL history) and restores the Edfali scenario to Healthy baseline. It does not seed a new workspace.`
Preflight: same five checks as `prepare-case-a` (button `Preflight`).
Run: field `Confirmation phrase` hint `Type RESET CASE A to enable Run.`; button `Run`. Result heading `Reset complete` with lines `Reset counts: links ‹n›, applications ‹n›, attempts ‹n›, disputes ‹n›`, `Edfali scenario: healthy baseline (failure 0%, SUBMIT weight 40, timeout-hang weight 14)`, a read-only verifier block for `case-a-healthy-scenario`, and list `Data Lab just did these for you:`:
1. `Reset the fixed Sandbox lab merchant workspace.`
2. `Restored Edfali to Healthy baseline on the Sandbox plane.`
Failure heading `Reset failed` with failed step (`reset` or `preset`) and redacted message. Reset clears the session's `lastPreparedLinkKey`; `datalab-case-a-ready` then reports no prepared link.

## `/data-lab/actions/find-case-b` — Find one confidential AML case

H1: `Find one confidential AML case`
Badge: `Live (read-only)` · `Read-only`
Purpose: `Finds one seeded confidential open AML case and checks the owning merchant and non-AML OPERATOR accounts exist. Read-only; it changes nothing and shows only non-confidential identifiers.`
Preflight button `Preflight`; render these four criteria rows with their exact codes/labels on page load (status `Not run yet`) and update them after a click; preflight result heading `Preflight result` is rendered after the click even when failed. Checks:
- `CREDENTIALS_PRESENT` — `Data Lab verifier credential is present on this server`
- `AML_READ` — `Verifier session can read the AML case queue`
- `OPERATOR_ACCOUNT` — `uat.operator@pg.dev exists with role OPERATOR and no AML authority`
- `MERCHANT_ACCOUNT` — `The owning merchant fixture account exists for the case's merchant`
Preflight result text same style as above. This action has no confirmation phrase. Exact preflight failure `detail` templates follow screens/08 (missing credential / admin login / merchant login / API-contract sentence); missing account or canonical case is:
- `Check failed — missing account: <email>. Ask the operator to run core-rs admin seed-uat.`
- `The seed has no confidential open case. Report this to the operator; Data Lab does not create one.`
- `Check failed — uat.operator@pg.dev does not have the OPERATOR role and 8-key authority set. Ask the operator to run core-rs admin seed-uat.`
- `Check failed — uat.caseb.owner@uat.local is not bound to the canonical Case B merchant. Ask the operator to run core-rs admin seed-uat.`
Button: `Run` (enabled only after a passing preflight for this page session; keep an explicit `Preflight` button and require it once per page view).
Result card heading `Confidential case found (non-confidential identifiers only)`:
```
caseId: ‹uuid›
caseRef: AML-…
subjectReference: PA-…
merchantEmail: ‹email›
confidential: true
allowedRole: COMPLIANCE or MLRO   (API returns ["COMPLIANCE","MLRO"]; UI joins with " or ")
deniedRole: OPERATOR
accounts: uat.operator@pg.dev / uat.caseb.owner@uat.local
```
Exact list `Data Lab just did these for you:`:
1. `Found one seeded confidential open AML case and returned only its non-confidential identifiers.`
2. `Confirmed the owning merchant account and the non-AML OPERATOR account exist.`
3. `Pre-filled the reviewer, operator and merchant comparisons for the shared ready check.`
Explicit redaction note under the card: `The result never includes trigger_reason, reviewer_notes, evidence rows, amount, subject name or case narrative. Those stay in the confidential review screens.`
If no case exists: result heading `No confidential AML case found`; line `The seed has no confidential open case. Report this to the operator; Data Lab does not create one.` No fake data.
If account missing: `Check failed — missing account: ‹email›. Ask the operator to run core-rs admin seed-uat.` No fake data.

## Data Lab API contract (server)

- `GET /api/datalab/actions` → `{actions:[{id,title,plane,mutates,risk,confirmPhrase|null,description,replaces[]}]}`.
- `POST /api/datalab/actions/:id/preflight` → `{actionId, ok, checks:[{code,label,ok,detail}], checkedAt}` (read-only; never mutates; HTTP 200 even when `ok:false`).
- `POST /api/datalab/actions/:id/run` body `{confirmPhrase?:string}` → `{actionId, ok, result?:object, didForYou:string[], error?:{step,code,message}, verification:VerificationResult, logId}`. Validation errors: 400 `{code:"CONFIRMATION_REQUIRED"|"PREFLIGHT_REQUIRED", message}`; 409 `{code:"PREFLIGHT_FAILED"|"PLANE_MISMATCH", message}`; 403/401 from session guards; upstream failures mapped to `{ok:false,error:{step,code,message}}` with HTTP 200 (the action result), never a hard-coded success. Preflight is cached per browser session and action for the current server boot only (a successful preflight in another session never authorizes this session); miss/expiry → 400 `PREFLIGHT_REQUIRED`; a cached failed preflight → 409 `PREFLIGHT_FAILED`. `verification` is always present: `case-a-ready` for prepare-case-a (ready = PASSED), `case-a-healthy-scenario` for reset-case-a (ready = PASSED), `datalab-case-b-ready` for find-case-b (ready = PASSED). Workspace counts in prepare results are read from `GET /api/v1/admin/sandbox/merchants/<merchantId>/overview` → `counts.wallets/ applications/links/attempts` (payments = attempts).
- `GET /api/datalab/logs?limit=25` → `{logs:[{id,actionId,result,durationMs,createdAt,summary}]}`; stored `summary` is redacted at write time.
- Every unsafe route requires the `uat_sid` cookie, `x-pg-uat-csrf` header and same-origin checks (`screens` + WP-01).
