# System Atlas — UAT Redesign Plan

Status: **Draft for Gate A selection** (concept A recommended; see `concepts/README.md`). Gate B approval is required before committing `design/16-uat-redesign/1214/`. Design date: 2026-12-22. Planner model: deepseek-v4.1-flash.

Sources of truth: Rust code in `backend-rs/`, current live test stack (`deploy/deploy.local.env`), observed evidence in `audit.md`. Old UAT prose, old docs and `project-design` claims were treated as unconfirmed.

Requirements R1–R8 are mandatory and are traced in `coverage-matrix.md` (47 capabilities, no blank cells). R9 is satisfied by the System Atlas map + live route progress (see `concepts/README.md`).

---

## 1. Concept and what changes

**Chosen concept (recommended, pending Gate A): System Atlas.** A map-first guide with 6 routes and 25 standalone stations. No acts, story cast, cards, parity labels, known-bug register or manual checkboxes survive. The learner sees where a payment sits in the whole system, does one real action, and the test server proves the result from real state.

Core shifts:
1. **From 18-act narrative to 6 routes / 25 stations** — each station can be opened directly and prepares its own fixture; no mid-story dependencies (R1/R2).
2. **From manual checkboxes to server proofs** — the client cannot submit a passing verdict; every `PASSED` comes from a proof executed by the test-server lab bridge against real APIs/DB (R3/R6).
3. **From card wall to one plain surface** — six fixed blocks per station, one primary action, one collapsed `For engineers` fold with endpoint, request/response, state change, code path, logs (R3/R4/R5).
4. **From broken Data Lab to Test Bench** — 27 legacy action IDs mapped to server-side, scoped, audited lab actions; no pasted JWTs, DB URLs or repo toolchains (R7).
5. **From Rust/TS parity to no parity** — remove parity UI, data, types, scripts, docs, parity-only tests; re-cover behaviours against Rust (R8).
6. **New teaching device** — live route progress: when a real payment is triggered, the map strip shows where the money is as proofs advance; the same facts stay readable as words (no reliance on animation) (R9).

Reuse disclosure: see `concepts/README.md` (only stable lab action IDs, factual provider/test values and Rust endpoints reused; all copy/layout rewritten). Any reused item requires Gate A approval; none of the old story/copy/cards is retained.

---

## 2. Entry point, navigation, progress and reset

### 2.1 Entry point `/`
Exact top-level screen:
- Chrome per `screens/README.md` §2.
- Lead (`home.lead`), one primary button `home.next` = "Continue: <next unproven station>" (or "Start here" when none proved), secondary "Find a task", "Test Bench", "Coverage".
- **Map**: six plain place nodes (`Checkout page`, `Our web gate`, `Safety checks`, `Bank or Fake Rails`, `Money record (ledger)`, `Queue and admin screens`) with 25 station markers grouped into 6 route bands. The map is a navigation index, not decoration: each marker is a link with a one-line title; hovering/focusing shows the station outcome. A "List view" toggle renders the same 25 stations in a simple table (title, route, proved/not proved, minutes) for keyboard/screen-reader/search use.
- Legend (`home.mapLegend`) explains the six places in everyday words.
- No cards, no dashboard metrics, no defect/known-bug watchlist, no story cast, no parity/deviations tab.
- Empty state for search; loading state skeleton text "Loading your run…"; error state "Cannot reach the test server: <reason>. Open Run settings." Custom 404 `notFound` screen.

### 2.2 Routes and stations
- `/route/:routeId` — route intro (one sentence, station list, "Start with first unproved station"); exact IDs `route-1-foundations`, `route-2-payments`, `route-3-money-rules`, `route-4-sandbox-evolution`, `route-5-operations`, `route-6-learn-signoff` (titles and purpose sentences are the exact headings/quoted lines in each `screens/route-*.md`).
- `/s/:stationId` — station screen; direct link always works; data `stationId` fixed list in `screens/README.md` §5. URL pushed with `history.pushState`; `popstate` restores screen and scroll; reload keeps station. A station whose fixture is Sandbox and which opens an Admin page names the exact `/sandbox/mirror/...` URL in its `Do this` text; that route sets sandbox mode and every `/v1/admin/...` call goes to the Sandbox core. Live-fixture stations use normal Admin URLs.
- `/test-bench` and `/test-bench/:actionId` — Test Bench table/detail; direct link opens action detail with Preview/Run; no card wall.
- `/coverage` — capability matrix computed from proof runs; columns capability, code location, station, proof, work package, status; no blanks.
- `/settings` — Run settings: auto-written connection summary, "Test connections", test account roles with one-time session handoff buttons, "Reset my progress".
- `/runs/:runId` — summary/export: proof counts, blocked-external list with reasons, defect list, export Markdown/JSON.
- `/glossary/:slug?` — glossary list/detail; `/search` — server search across stations/terms/actions (client-side index over the generated content is acceptable if exact and deterministic).

### 2.3 Progress and reset
- Progress is per test-server run + tester identity; counts only server-proved stations. A station can be `NOT_STARTED`, `NEEDS_DATA`, `READY`, `CHECKING`, `PASSED`, `FAILED`, `BLOCKED_EXTERNAL` (or `BLOCKED_ENV` for a fixable test-server prerequisite). `FAILED`/`BLOCKED_*` never count as passed.
- `Reset my progress` is in `/settings` with the exact confirmation modal (`settings.resetConfirm`). It resets only UAT station results/proofs/notes/defects for the current run; it does not change test-server data. It never deletes another tester's run.
- Test data reset is separate: only in Test Bench actions with explicit scope and confirmation phrases (never implicit from station reset). The test-server UAT deployment is single-tester (one active tester name/run `run-test-server`); concurrent testers are not supported and the UI warns when another tester saved a newer note/proof.
- Re-running a station after fail re-checks real state; it can become PASSED if the state now matches. Re-opening a passed station shows its proof evidence and "Run again"; a later failed re-check revokes PASS until fixed.
- No manual verdict or checkboxes anywhere; Notes are optional free text; `Log a defect` creates a defect bound to station/proof evidence.

### 2.4 Sign-in handoff and Run settings
- Deployment (`pgctl`) writes `/etc/pg/uat-studio/config.env` with exactly these non-secret keys (WP-01): `TESTING_SERVER=true`, `UAT_RUN_ID=run-test-server`, `UAT_LAB_URL`, `UAT_LAB_SANDBOX_URL`, `ADMIN_FRONT_URL`, `MERCHANT_FRONT_URL`, `CHECKOUT_FRONT_URL`, `FAKE_RAILS_FRONT_URL`, `ADMIN_API_URL`, `MERCHANT_API_URL`, `CHECKOUT_API_URL`, `FAKE_RAILS_API_URL`, `CORE_LIVE_URL`, `CORE_SANDBOX_URL`, `OBJECT_STORAGE_URL`, `BACKUP_DAEMON_URL`, `MAIL_INBOX_URL`, `RELEASE`, `APP_COMMIT`, `ADMIN_MAKER_EMAIL`, `ADMIN_CHECKER_EMAIL`, `ADMIN_SECURITY_EMAIL`, `MERCHANT_EMAIL`, `FAKE_RAILS_TESTER_EMAIL`. `pg-uat-studio.service` receives systemd `LoadCredential` files `UAT_LAB_CA/CERT/KEY` (files `tls-ca`, `uat-lab-client-cert`, `uat-lab-client-key`), `UAT_READONLY_DATABASE_URL` (`pgw_uat_ro`), `UAT_SANDBOX_READONLY_DATABASE_URL` (`pgw_uat_sandbox_ro`), `FAKE_RAILS_CONTROL_TOKEN` (for handoff ticket issue only); it does not receive any write/admin database URL or the test-account password. `pg-core-back` receives `UAT_LAB_DATABASE_URL_PATH` (`pgw_uat_ro`), `UAT_TEST_PASSWORD_PATH`, `UAT_LAB_TLS_CA_PATH`/`UAT_LAB_TLS_CERT_PATH`/`UAT_LAB_TLS_KEY_PATH` (`tls-ca` + `uat-lab` leaf), `UAT_LAB_ENABLED=true`, `TESTING_SERVER=true` (no Fake Rails control/seeder token; keep the existing separation); `pg-core-sandbox` receives `UAT_LAB_DATABASE_URL_PATH` (`pgw_uat_sandbox`), `UAT_LAB_SANDBOX_ADMIN_DATABASE_URL_PATH` (Sandbox owner, used only by `pg-reset-full-sandbox-db`), `UAT_TEST_PASSWORD_PATH`, its existing `FAKE_RAILS_CONTROL_TOKEN_PATH`/`FAKE_RAILS_SEEDER_TOKEN_PATH`, `UAT_LAB_TLS_CA_PATH`/`UAT_LAB_TLS_CERT_PATH`/`UAT_LAB_TLS_KEY_PATH`, `UAT_LAB_ENABLED=true`, `TESTING_SERVER=true`; every core lab credential is a `LoadCredential` file (`_PATH`/`%d/` env only). UAT never renders these values. Exact token-to-config mapping is in `screens/README.md` §4.
- New test-server-only single-use ticket exchange:
  - **Admin and Merchant:** Atlas `POST /api/handoff/:portal` body `{role}` (`portal` is `admin|merchant`; `admin` role `maker|checker|security`, `merchant` role `merchant`) calls core lab `POST /internal/uat/handoff-ticket` over mTLS. Core resolves the configured account (`dev-admin@payment-gateway.local` for admin maker, `dev-checker@payment-gateway.local` for admin checker (`MLRO`), `uat-security@pg.local` for admin security (`SECURITY_ADMIN`), `dev-merchant@payment-gateway.local` for merchant), confirms MFA is off, stores a random 256-bit ticket hashed with SHA-256 in Redis key `uat:handoff:<sha256>` with TTL 60 s and payload `{portal, role, accountId, oneTime:true}`, and returns `{ticket, expiresAt, accountIdentifier, role}`. Atlas reads the portal base URL from its own deployed `/etc/pg/uat-studio/config.env` (`ADMIN_FRONT_URL` or `MERCHANT_FRONT_URL`; never from core or request headers), returns `{ok:true,url: portalBaseUrl + "/uat-handoff?ticket=" + ticket, expiresAt, portal, role}` and opens it in a new tab. The portal `/uat-handoff` page calls its same-origin edge endpoint `POST /api/v1/admin/auth/uat-exchange` or `POST /api/v1/merchant/auth/uat-exchange` with `{ticket}`. The edge forwards to core lab `POST /internal/uat/handoff/exchange` over mTLS; core validates the Redis key, deletes it atomically (single use), checks portal matches, creates a normal session for the account through the same session service as login, and returns the normal login-shaped response (token or cookie) to the edge and portal. The portal stores it in its normal auth state, removes `ticket` from the URL with `history.replaceState`, and navigates to its dashboard.
  - **Fake Rails:** Atlas `POST /api/handoff/fake_rails` calls Fake Rails control `POST /control/v1/portal/handoff-ticket` with the server-side `FAKE_RAILS_CONTROL_TOKEN` over the existing internal TLS control link. Fake Rails stores a random 256-bit ticket hashed with SHA-256 in its PostgreSQL table `fake_portal_handoff_tickets` (`ticket_hash PRIMARY KEY, account_identifier, expires_at, consumed_at`) with TTL 60 s for `tester_admin`, and returns `{ticket, expiresAt, accountIdentifier:"tester_admin", role:"tester"}`. Atlas reads `FAKE_RAILS_FRONT_URL` from its own config.env, returns `{ok:true,url: FAKE_RAILS_FRONT_URL + "/uat-handoff?ticket=" + ticket, expiresAt, portal:"fake_rails", role:"tester"}` and opens it. Fake Rails portal `/uat-handoff` calls same-origin `POST /portal-api/auth/uat-exchange` with `{ticket}`; Fake Rails consumes the ticket atomically, creates its normal portal session cookie and CSRF token, and returns `{user, csrfToken}` exactly like its normal login response. The portal removes the ticket from the URL and opens the dashboard.
  - Refusals: `403 UAT_HANDOFF_DISABLED` when `TESTING_SERVER=false` or environment is production; `401 UAT_HANDOFF_INVALID` for unknown/replayed ticket; `401 UAT_HANDOFF_EXPIRED` for expired ticket; `409 UAT_HANDOFF_MFA_ENABLED` if a test account requires MFA. The `/uat-handoff` pages set `Referrer-Policy: no-referrer`; no password or session token ever appears in the URL; audit rows `UAT_HANDOFF_ISSUED` and `UAT_HANDOFF_EXCHANGED` are written with actor/service and portal, never the ticket.
- Handoff refusal messages are exact user-facing copy (returned as the API `message` and shown by the portal/Atlas error extractor): `UAT_HANDOFF_DISABLED`: "Test sessions are disabled on this server."; `UAT_HANDOFF_INVALID`: "This test-session link is invalid or already used."; `UAT_HANDOFF_EXPIRED`: "This test-session link has expired. Open Run settings to try again."; `UAT_HANDOFF_MFA_ENABLED`: "This test account requires MFA. Ask the test-server owner to disable MFA for the test account."; `UAT_HANDOFF_ACCOUNT_INACTIVE`: "This test account is not active.". Atlas shows the returned message unchanged; it never shows a password or token. S-02 uses password reset + real MFA for a disposable account, not handoff.
- `cli-dev-users` also creates/resets `uat-finance@pg.local` (role `FINANCE`, status `ACTIVE`, MFA off, all admin authorities) in both Live and Sandbox databases. It has no handoff button; S-10's Sandbox chargeback resolver lookup requires an active FINANCE user in the Sandbox database. `uat-support@pg.local` (role `SUPPORT`, status `ACTIVE`, MFA off) is created by `fx-aml` in Live for the S-16 confidential-read probe; it has no handoff button either.
- Run settings `Test connections` performs the real checks listed in `screens/README.md` §3; never labels TCP-only reachability as healthy.

---

## 3. Proof engine — the system decides pass/fail

### 3.1 Architecture
```
Atlas browser  ──(same-origin /api, no secrets)──►  pg-uat-studio (Bun)
                                                      │  mTLS client cert CN=uat-lab
                                                      ▼
                                     core-rs Live / Sandbox: /internal/uat/*
                                       ├─ GET  /actions, POST /actions/:id/preview|run
                                       ├─ GET  /jobs/:id
                                       ├─ GET  /proofs/:id      (read-only assertions)
                                       └─ POST /handoff-ticket, POST /handoff/exchange
                                                      ▼
                                  PostgreSQL 18 (dedicated read-only + lab roles) / Fake Rails / object vault / backup mTLS APIs
```
- **Enablement guard:** the seven `/internal/uat/*` routes are always registered in the mounted route table (679 core routes); every handler returns `404 UAT_LAB_DISABLED` unless `TESTING_SERVER=true`, deployment is not production, and `UAT_LAB_ENABLED=true`. The client certificate CN `uat-lab` is a deploy-provisioned internal-CA leaf delivered only to `pg-uat-studio` via systemd `LoadCredential`; production PKI/plan refuses creating/accepting this CN. `/internal/uat/handoff/exchange` is the single CN exception: it accepts only `admin-edge` (portal `admin`) or `merchant-edge` (portal `merchant`), validated again in the handler; every other `/internal/uat/*` route requires `uat-lab`. `uat-lab` is also accepted on the two read-only auth endpoints `/internal/auth/jwks.json` and `/internal/auth/introspect` (proof `P-20-EVOLUTION`), and is refused on every other `/internal/*` route; edge certs are refused on `/internal/uat/*` except exchange. Core also checks no personal/user session can call `/internal/uat/*`.
- **Two-core lab routing:** both `pg-core-back` (Live) and `pg-core-sandbox` (Sandbox) mount `/internal/uat/*` with the same `uat-lab` mTLS CN; each process uses only its own database (`DATABASE_URL`) plus `UAT_LAB_DATABASE_URL` for read-only/reset work (Live core `pgw_uat_ro`; Sandbox core `pgw_uat_sandbox`) and, on the Sandbox core only, `UAT_LAB_SANDBOX_ADMIN_DATABASE_URL` for the full-Sandbox rebuild action. `pg-uat-studio` calls Live core at `UAT_LAB_URL` and Sandbox core at `UAT_LAB_SANDBOX_URL`. Action descriptors carry `plane: "LIVE"|"SANDBOX"|"BOTH"|"FAKE_RAILS"`: `LIVE` runs on Live core; `SANDBOX` runs on Sandbox core; `FAKE_RAILS` runs on Sandbox core using its existing server-side Fake Rails control token with the `SANDBOX` namespace (never a client token; Live core intentionally receives no Fake Rails control credentials); `BOTH` runs the action sequentially on Live and Sandbox cores, returns `ok:true` only when both return `ok:true`, and returns `evidence:{live,sandbox}` and merged output/summary. Preview follows the same routing. Action-plane assignments are listed in §5.3.
- **Shared fixture identity:** `dev-merchant@payment-gateway.local` has one Live user/merchant/wallet/application identity. When `UAT_LAB_ENABLED=true`, the Live core writes (on boot if the accounts exist and after `cli-dev-users`) the JSON `uat:lab:identity` to the plane-neutral shared Redis DB0: `{merchantEmail, merchantUserId, merchantId, walletId, applicationId, adminUserId, checkerUserId, securityUserId, financeUserIdLive}` (IDs only, no secrets/passwords). Sandbox fixtures read that key and materialise the same merchant/application/wallet IDs (plus the mirror user row for `merchantUserId` with email `sandbox+<merchantUserId>@sandbox.local`, role `MERCHANT_ADMIN`, `app_scope_ids:[applicationId]`, `ACTIVE`, no password) through real/guarded test-server writes before creating fixture records. If the key is absent, a fixture returns `passed:false`/`blocker:{code:"FIXTURE_MISSING",plain:"Test accounts are not prepared yet.",prepareAction:"cli-dev-users"}`; it never invents IDs. This makes the Live→Sandbox session mirror and every fixture share the exact same merchant/application/wallet IDs.
- **Proof routing:** each proof runs on the core matching its station fixture plane, with these exact exceptions: `P-01-TRUST`, `P-18-SANDBOX` and `P-19-TESTBENCH` are evaluated on both cores and merged (`passed:true` only when both fragments pass; evidence `{live,sandbox}`; any blocker from either fails/blocks); `P-25-SIGNOFF` is evaluated locally by the UAT server. Live proofs are `P-01` (merged Live fragment), `P-02-SIGN-IN`, `P-03-ACCESS`, `P-04-SETTINGS`, `P-05-ONBOARD`, `P-06-WORKSPACE`, `P-14-CASHOUT`, `P-16-AML`, `P-20-EVOLUTION`, `P-21-BACKUP`, `P-22-VAULT`, `P-23-MONITOR`, `P-24-ACADEMY`, `P-24-COMPANION`; Sandbox proofs are `P-01` (merged Sandbox fragment), `P-07-PROVIDER`, `P-08-CHECKOUT`, `P-09-1`, `P-09-2`, `P-09-3`, `P-10-REFUND`, `P-10-DISPUTE`, `P-11-RECONCILE`, `P-12-LEDGER`, `P-13-PRICING`, `P-15-GOVERNANCE`, `P-17-REPORTS`, `P-18-SANDBOX` (merged Sandbox fragment), `P-19-TESTBENCH` (merged Sandbox fragment). `P-01-TRUST` Live fragment checks Live `/health` (`providerPolicy.executionPlane`, `leader.endpoint.database`, `workers`), SQL `current_database()`/`schema_versions`=54, all 29 enabled worker names, edge health, Fake Rails `/ready`, vault, backup, mail and Redis plus untrusted/no-certificate refusal; Sandbox fragment checks Sandbox `/health`, SQL database/schema 54, the same 29 workers and its no-certificate refusal. `P-19-TESTBENCH` Live fragment checks the Live action registry (52 descriptors from `action-registry.md`), Live action-log rows since station start for `fx-settings` and `cli-verify-route-inventory`, and secret-param refusal on `cli-dev-users`; Sandbox fragment checks the Sandbox registry and Sandbox log rows since station start for `sbx-seed-demo`, `pg-reset-links-pos` and `fr-chaos-preset` plus no accepted forbidden Live mutation. Each core reads only its own database; proofs called with `?since=<station started_at>` use that instant for after-station-start assertions. No proof may read the other core's database directly.
- **Station start boundary (`since`):** UAT server records `station_started_at` (UTC `started_at` column in `station_progress`) when a station is first opened in a run and resets it when `Prepare this step` or `Reset this step` runs. Every core proof request carries `?since=<RFC3339 UTC>`; core proof queries use `created_at >= since` for every 'after station start' / 'after this station opened' assertion. A time-bound proof called without `since` returns `passed:false` with blocker `{code:"STATION_START_REQUIRED",plain:"Open the station and run Prepare before checking this proof."}`, never a whole-table pass.
- **Read-only proof queries:** `pgw_uat_ro` role (`SELECT` on explicit views/tables only, statement timeout 5 s, read-only transaction); no raw SQL from browser; proof ids are fixed enum in Rust code, not user-supplied query strings. Proof response contract:
```json
{
  "proofId": "P-09-1",
  "stationId": "S-09-UNKNOWN",
  "since": "2026-12-22T12:00:00Z",
  "passed": true,
  "checkedAt": "2026-12-22T12:00:00Z",
  "expected": [{"fact":"attempt.status","equals":"UNKNOWN"}],
  "observed": {"attemptReference":"PAY-...","status":"UNKNOWN","caseReference":"CASE-2026-...","journalEntries":0},
  "evidence": {"attemptId":"...","caseId":"...","endpoint":"GET /internal/uat/proofs/P-09-1"},
  "failureReason": null,
  "blocker": null
}
```
  If a prerequisite is missing, the proof returns `passed:false`, `blocker:{code:"FIXTURE_MISSING", plain:"Test data is not prepared yet.", prepareAction:"fx-silent-bank"}`; the UI shows `station.prepareFirst` + Prepare button. A proof never returns `passed:true` for missing data or skipped checks.
- **Final sign-off proof:** `P-25-SIGNOFF` is computed by the UAT server proof runner (not core) from the stored proof records, live coverage projection, real connection checks and in-memory export secret/parity scan; every other proof id is served by core `/internal/uat/proofs/:id`. Both paths use the same proof result contract and persist to the same `proof_results` table.
- **Proof runner persistence:** UAT `proof_results` table stores `(run_id, station_id, proof_id, passed, evidence_json, checked_at, server_release)`; station status is derived from all required proofs of the station. `PUT /api/runs/:id/steps/:stepId` manual `verdict` is removed/410; snapshot import accepts only notes/defects, resets proofs to not-started. Exports include proof evidence, never trustworthy manual flags.
- **Polling and recheck:** after a guided action, UI polls `GET /api/runs/:id/stations/:stationId/proofs` every 1.5 s for up to 20 s; then shows `Check again`. Proofs are idempotent read-only, so polling is safe. The action itself is recorded once by the lab bridge; proofs do not mutate.
- **UI test-only hooks for gate:** each station exposes `data-station-id`, `data-proof-id`, result box `data-proof-state="passed|failed|blocked|ready|not_checked"` and evidence `<pre data-proof-evidence>` for live Playwright gates. They are not visible decoration and do not hold secrets.
- **Proof IDs:** every station lists required proofs in its screen spec (e.g. `P-09-1`, `P-09-2`, `P-09-3`). All proof ids are registered in `core-rs` and tested by `gates/`; unknown proof id returns 404, never a default pass.

### 3.2 Proof catalogue (by station)
| Station | Proof IDs | Real assertions (summary) |
| :--- | :--- | :--- |
| S-01-TRUST | P-01-TRUST | `/health` `providerPolicy.executionPlane`, `leader.endpoint.database`, `workers` (29 enabled names) and SQL `schema_versions` = 54; mTLS refusal without cert and with untrusted cert; authenticated vault/backup/mail/PG/Redis responses |
| S-02-SIGN-IN | P-02-SIGN-IN | password reset completed; MFA login success; session issued; logout revocation/rejected old session |
| S-03-ACCESS | P-03-ACCESS | invitation accepted→activation by different user; self-approval refused; authority denial probe |
| S-04-SETTINGS | P-04-SETTINGS | setting changed+restored with history notes; template EN+AR; real SMTP message received |
| S-05-ONBOARD | P-05-ONBOARD | merchant ACTIVE; join request approved; clean/infected KYB docs; P1 case; maker≠checker; payout hash |
| S-06-WORKSPACE | P-06-WORKSPACE | wallet/application linked; API token hash+scopes; webhook delivery signed 2xx; POS screen; external link |
| S-07-PROVIDER | P-07-PROVIDER | credential write-only verified against Sandbox Fake Rails; route probe health; 12 gate rows; built-in offline contract suite outcome recorded honestly; version approved; immutable classification; AI transcript endpoint returns a valid kit and the real spec verifier accepts the fixture spec (no write) |
| S-08-CHECKOUT | P-08-CHECKOUT | link amount; route pause excludes rail; amount/PAN 400; one SUCCEEDED attempt; step log; SSE event |
| S-09-UNKNOWN | P-09-1..3 | UNKNOWN + busy link + one open case + no entry; late approve+inquiry→SUCCEEDED/resolved/balanced entry; one outbox event/no duplicate plus signed duplicate-callback dedupe probe |
| S-10-REFUND-DISPUTE | P-10-REFUND, P-10-DISPUTE | 5.000 partial refund + 4.800/0.200 reversal; 21.000 over-refund refused by the real refund cap; dispute evidence attachment in the vault; `LOST` resolved through the real Sandbox resolver with a separate FINANCE executor id and balanced 25.000 = 24.000 + 1.000 entry |
| S-11-RECONCILE | P-11-RECONCILE | completed run all matched/0 unresolved; totals equal; settlement balanced/idempotent; XLSX refusal; MT940/camt preview |
| S-12-LEDGER | P-12-LEDGER | entry balanced; invariant drift 0; checkpoint advanced; repair plan no extra lines; append-only refusal probe rolled back |
| S-13-PRICING | P-13-PRICING | approved fee exact; approved velocity rule; first payment fee; second blocked/no entry |
| S-14-CASHOUT | P-14-CASHOUT | Live test-merchant cashout complete; one request per idempotency key; masked destination; processed by a different staff user; statement line; balanced payout entry; real 24-business-hour Tripoli SLA policy and processing inside it |
| S-15-GOVERNANCE | P-15-GOVERNANCE | approved suspension (maker≠checker); self-approval guard refusal probe; gapless hash chain and anchor verification; immediate emergency suspension with 24h ratify deadline and 48h grace |
| S-16-AML | P-16-AML | Live fixture hold/release balanced maker≠checker; confidential read neutral denial for SUPPORT; all 7 schemas PROVISIONAL and filing refused; incident timeline |
| S-17-REPORTS | P-17-REPORTS | verified/published spec; real execution rows; preview/print marker; XLSX parse; merchant scope denial; SERVER_PDF refusal |
| S-18-SANDBOX | P-18-SANDBOX | Sandbox plane/DB/isolation; 20 seeded emulated providers each with >=1 active route and verified credential set; portal `/ready` JSON; account state; preset; late tx/webhook replay; statement settlement; Live policy refusal |
| S-19-TESTBENCH | P-19-TESTBENCH | both cores merged: 52 action ids (27 legacy + 25 fixtures) with plane/scope/risk/defaults/stationId from `action-registry.md`; core-local `uat_lab_action_log` rows checked for Live actions on Live and Sandbox/Fake Rails actions on Sandbox; secret-param refusal with no mutation; forbidden Live mutation/plane guard; no URL/token inputs |
| S-20-EVOLUTION | P-20-EVOLUTION | scoped override+rollback; flag/policy/worker approval/resume; sync audit; event cursor; JWKS/introspection |
| S-21-BACKUP | P-21-BACKUP | full PASSED after station start; drill PASSED with non-zero lines, zero drift/mismatches, audit check ok, object-storage check ok with decrypted samples; policy changed by maker≠checker and reflected by daemon; no fake on summarize_wal off |
| S-22-VAULT | P-22-VAULT | plane-isolated active object/hash/lock; legal hold maker≠checker blocks GC; all 6 maintenance job results with real counts/audit rows |
| S-23-MONITOR | P-23-MONITOR | 29 enabled runtime workers (30 names when `WORKER_RETENTION_ENABLED=true`, incl. `AmlMonitoringWorker` and `SandboxRefundRecoveryWorker`); outbox/job/notification drain/retry; keyed monitor case opens and SOURCE_CLEARED auto-resolves |
| S-24-GUIDE-ACADEMY | P-24-ACADEMY, P-24-COMPANION | guide counts; persisted progress; server-graded lab/exam; opaque cert valid→revoked; merchant guide; companion hash/zero leak |
| S-25-SIGNOFF | P-25-SIGNOFF | all non-external capabilities proved; no blank; export real evidence/no parity/no secrets; connections verified |

### 3.3 Failure-path proofs (explicit)
Each proof above includes at least one negative assertion where the capability has a refusal path: PAN/amount tamper (S-08), over-refund (S-10), XLSX (S-11), append-only mutation (S-12), velocity block (S-13), self-approval (S-03/S-15), confidential AML read denial (S-16), cross-merchant report denial (S-17), Live emulated policy refusal (S-18), Live mutation refusal/scope guard (S-19), JWKS bad signature (S-20), GC legal-hold exclusion and real rewrap/av-scan job counts (S-22), monitor clear (S-23), certificate revocation (S-24). If a failure path cannot be exercised on the test server, the proof must return `BLOCKED_EXTERNAL` with a reason, never `passed:true`.

**Failure-path evidence required in `REVIEW.md` and the final sign-off:** wrong-password/wrong-MFA/revoked-session (`P-02` + Rust auth tests), duplicate open approval `APPROVAL_ALREADY_PENDING` (Rust/core tests + `P-03` self-approval probe), invitation/activation gate (`P-03`), tampered amount/PAN (`P-08`), paused-route exclusion (`P-08`), single-use link/duplicate confirm/slot-conflict (`P-08`/`P-09` probes + `pg-guard`/`pg-flow-engine` tests), over-refund and zero-remaining chargeback (`P-10` + finance tests), XLSX refusal (`P-11`), append-only mutation refusal (`P-12`), velocity block (`P-13`), self-approval refusal (`P-03`/`P-15`), SUPPORT confidential AML denial (`P-16`), cross-merchant report denial and `SERVER_PDF` 501 (`P-17`), Live policy refusal and Sandbox-only plane guards (`P-18`/`P-19`/`P-22`), invalid/expired/replayed handoff ticket (`P-25` + WP-03 gate), unsupported maintenance jobs 500 (`P-22`), monitor case clear (`P-23`), certificate revocation (`P-24`), and the Rust-only refusal/negative suites listed in `coverage-matrix.md` rows (wrong OTP terminal/cooldown, cancel/expire, malformed success body, currency mismatch, refund idempotency/recovery, chargeback reserve/ceiling/merchant-direct, maintenance window exclusion, restore manifest partial failure, object locks/legal hold, report XSS/zip-bomb). The reviewer records each command/test output and ensures no required path is only narrated; any path that cannot be exercised must return an explicit blocker in the proof/REVIEW rather than being implied covered.

**Proof plane summary for the catalogue above:** S-01's `P-01-TRUST` is merged from both cores; S-02..S-06 Live; S-07..S-09 Sandbox; S-10 Sandbox; S-11 Sandbox; S-12 Sandbox; S-13 Sandbox; S-14 Live; S-15 Sandbox; S-16 Live; S-17 Sandbox; S-18 merged both cores; S-19 merged both cores; S-20 Live; S-21 Live; S-22 Live; S-23 Live; S-24 Live; S-25 local UAT server. `P-20-EVOLUTION` is a Live proof even though it includes Sandbox reference sync because the audit row is written to Live (`sandbox_sync_audits` on Live core).

---

## 4. Screen specification summary

Screens are fully specified by files:
- `screens/README.md` — shared chrome (EN/AR exact), station block rules, state texts, routes, fixtures/tokens, station index.
- `screens/route-1-foundations.md` — S-01..S-06 exact station text, controls, proof, data, folds.
- `screens/route-2-payments.md` — S-07..S-11 exact station text (S-09 anchor hard flow).
- `screens/route-3-money-rules.md` — S-12..S-17 exact station text.
- `screens/route-4-sandbox-evolution.md` — S-18..S-20 exact station text.
- `screens/route-5-operations.md` — S-21..S-23 exact station text.
- `screens/route-6-learn-signoff.md` — S-24..S-25 exact station text.

All user-facing text is written in those files or the shared chrome table; coding agents must copy it verbatim (interpolating tokens) and must not author/rephrase screen copy. Any new UI label needed later requires a `questions.md` entry and planner copy.

Layout: max 760 px reading column, 16–17 px body, single column; no cards; fold `<details>` default closed; result box uses text + icon + border only (green/red/amber/grey); no emoji; no decorative gradients; focus ring high contrast; semantic headings/landmarks; keyboard reachable; RTL support (`dir=rtl`) with logical CSS properties; dark/light via tokens; no horizontal overflow at 360 px (map strip horizontally scrollable with visible fade and keyboard).

---

## 5. Test Bench / Data Lab — complete fix design

### 5.1 Why the old Data Lab failed (root causes)
See `audit.md` §4.1. Summary: deployed UAT release contains no repo/`cargo`/tools; service has no DB/Fake Rails/KMS env; 13 CLI/verification actions spawn subprocesses against missing paths (HTTP 500 `Executable not found in PATH: "cargo"`); `cli-seed-sandbox-providers` has no allowlist binding (400 `ACTION_NOT_ALLOWLISTED`); Fake Rails actions lack control token (401); Sandbox API actions demand pasted JWTs and have wrong paths/body/defaults; PG reset SQL uses invalid enum literals (`APPROVED`, `PENDING`), wrong tables (`academy_user_progress`/`academy_exam_attempts` do not exist), FK-unsafe link deletion, fail-open plane guard, malformed UUID scope widening, client-supplied DB URL/`allowLivePlane`; full-sandbox reset can report `ok:true` without work; tests only cover dry-run.

### 5.2 New architecture
1. **Core lab bridge** (`backend-rs/bins/core-rs/src/routes/uat_lab.rs`, mounted only in test-server condition, mTLS CN `uat-lab`):
   - `GET /internal/uat/actions` returns 27 action descriptors + fixture actions with id, label, description, scope (`SANDBOX_FIXTURE`, `TEST_FIXTURE`, `READ_ONLY`, `FAKE_RAILS`), risk, confirmation phrase, params schema, timeout class.
   - `POST /internal/uat/actions/:id/preview` computes a redacted plan (SQL statements/HTTP request/CLI-equivalent action) without changes; writes no success claim and no rows except preview log.
   - `POST /internal/uat/actions/:id/run` executes server-side with an explicit action-plane guard: every mutation must match its registry `plane` (`LIVE` runs on Live core only; `SANDBOX` runs on Sandbox core only; `BOTH` runs on both; `FAKE_RAILS` runs on Live core with `SANDBOX` namespace). The only allowed Live mutations are the enumerated `LIVE` test-fixture actions and `cli-dev-users`/`cli-db-seed` (both planes), all on this attested test server and scoped to fixture records; any action attempting a Live write outside that allowlist returns `403 LIVE_MUTATION_FORBIDDEN`, and a Sandbox action sent to Live returns `403 PLANE_MISMATCH`. Requests include an idempotency key, use a single transaction where DB, return structured `{ok, code, summary, outputText, evidence, auditId, durationMs}`; every call writes an action log including failures/confirmation rejection.
   - `GET /internal/uat/proofs/:id?since=<RFC3339>` read-only proof engine (see §3); `since` is required for time-bound proofs.
   - Deploy provisions `pgw_uat_ro` (SELECT-only whitelisted views/tables on Live), `pgw_uat_sandbox_ro` (SELECT-only on Sandbox) and `pgw_uat_sandbox` (Sandbox DB dedicated role with explicit grants for allowed leaf tables; NOT owner; no DELETE on append-only tables; no TRUNCATE; `statement_timeout=5s`, `lock_timeout=2s`), delivers `UAT_READONLY_DATABASE_URL`, `UAT_SANDBOX_READONLY_DATABASE_URL`, `FAKE_RAILS_CONTROL_TOKEN` (handoff only), and `uat-lab` mTLS material to `pg-uat-studio.service`, and delivers the lab database URLs, test password, `uat-lab` mTLS files and (Sandbox core only) the existing Fake Rails credentials to `pg-core-back`/`pg-core-sandbox` as specified in §2.4/WP-01, via systemd `LoadCredential`/`Environment=` (not readable by other users; never rendered to UI).
   - Core test-server env flags `TESTING_SERVER=true`, `UAT_LAB_ENABLED=true`, `DEPLOY_ENV != production`; production deploy validation refuses both.
2. **UAT server Test Bench API** (`uat-studio/server/test_bench/`):
   - `GET /api/test-bench/actions`, `POST /api/test-bench/actions/:id/preview|run`, `GET /api/test-bench/logs`; proxies to core lab bridge over mTLS; validates action id/confirmation server-side; no `databaseUrl`/`bearerToken`/`fakeRailsToken`/`allowLivePlane` parameters accepted (reject with 400 `SECRET_PARAM_FORBIDDEN`).
   - `POST /api/runs/:id/fixtures/:fixtureId/prepare` maps a fixture action through `runAction` and returns resolved tokens (WP-04 exact contract); same confirmation rules for any reset.
3. **Test Bench UI** (`uat-studio/web/src/views/TestBench*`):
   - One searchable table (not 27 cards), category filter chips as plain text tabs, columns: action name, scope, what it changes, risk, Preview/Run. Detail drawer shows exact preview, scope warning, required confirmation phrase input, params only from fixed schema, Run button, last log/evidence.
   - Routes `/test-bench`, `/test-bench/:actionId`; deep-linkable; mobile table becomes stacked definition list without horizontal overflow.
   - Every action has an "Open station" link; every station Prepare button uses the same fixture action.

### 5.3 Mapping of all 27 legacy Data Lab actions (none dropped)
| Legacy action ID | New Test Bench label | Scope/risk | Server implementation (no repo/cargo/token paste) | Root-cause fix verified by |
| :--- | :--- | :--- | :--- | :--- |
| `cli-dev-users` | Seed test staff and merchant accounts | Test fixtures / Safe | Lab action calls extracted core `cli::admin::dev_users` function with systemd `UAT_TEST_PASSWORD` + DB owner/lab seed connection | dev `core-rs` binary function test + live verify |
| `cli-db-seed` | Run base platform seed | Test fixtures / Safe | Lab action calls extracted `seed_base` against configured test DB (Live or Sandbox selected by action scope; base is safe reference) | core seed test + live idempotency proof |
| `cli-seed-sandbox-providers` | Provision 20 Sandbox providers | Sandbox fixture / Safe | Lab action calls `seed_sandbox_providers` on Sandbox core with `EXECUTION_PLANE=SANDBOX`; allowlist entry added | DB test count 20 + live provider listing |
| `cli-seed-case-showcase` | Create sample operator cases | Sandbox fixture / Safe | New `cases showcase` fixture seeder (17 representative types incl. UNKNOWN/CONFLICT/MISMATCH/CHECKPOINT_STALE/BACKUP_FAILED/REPORT_OVERDUE/KYB_SCAN_BACKLOG) idempotent by `uat_fixture` marker | DB test row types count + UI operator cases |
| `cli-seed-synthetic-compact` | Run multi-year synthetic Sandbox history (COMPACT) | Sandbox fixture / Moderate | Async lab job in Sandbox core (`seed synthetic` function) with profile locked to `COMPACT` only (reject any other profile), long timeout 15 min, progress polling, `months` mapped to `SYNTHETIC_YEARS_SPAN`; no arbitrary DB URL | DB marker/attempt count test + live async result |
| `cli-verify-transcripts` | Verify frozen report/chrome transcripts | Read-only proof / Safe | Core compiles embedded transcript assets (from release `share/db`/embedded) and checks SHA-256 against golden manifest; no cargo test | Rust golden test + live action result |
| `cli-verify-route-inventory` | Verify core and edge route policy | Read-only proof / Safe | Calls core `routes::check_policy_document` against mounted routes and edge route tables; returns route counts | core route tests + live action result |
| `cli-verify-golden` | Verify frozen golden vectors and snapshots | Read-only proof / Safe | Release ships `share/uat/golden` + `MANIFEST.sha256`; core/lab verifies all hashes in-process (no `sha256sum` path assumption) | gate test tamper fails + live pass |
| `cli-verify-codegen` | Verify generated database types against live PostgreSQL | Read-only proof / Safe | Calls extracted schema codegen check on Live core using `UAT_LAB_DATABASE_URL` (`pgw_uat_ro`); no cargo | core schema test + live pass |
| `cli-verify-companion` | Verify Companion snapshot and zero exam leak | Read-only proof / Safe | Release ships Companion content bundle/manifest hash; lab checks hash and forbidden exam-bank key absence via embedded verifier | companion content test + live pass |
| `cli-live-shadow-smoke` | Run test-server smoke flow | Read-only proof / Safe | Black-box live smoke: mTLS core health, edge health, test login, checkout initiate (or prepared fixture link), ledger check; no scratch DB/repo | live gated proof (S-25/P-01) |
| `cli-evolution-e2e` | Run Evolution v2 server checks | Read-only proof / Safe | Lab proof runs scoped config resolve/rollback, flags/policies, worker control approval, v2 token event feed, JWKS using real server state; fails on skip (no skip semantics) | live proof + core evolution tests |
| `cli-pgctl-sandbox-sync` | Sync reference data from Live to Sandbox | Live test fixture / Moderate (confirm `SYNC SANDBOX REFERENCE DATA` when `dryRun:false`; default params `{dryRun:true}`) | Lab action runs on Live core and calls the same `sandbox_sync` service as `POST /internal/admin/sandbox/sync` in-process (plan mode no confirm, execute writes a real `sandbox_sync_audits` row on Live; only `SANDBOX_SYNC_SAFE_TABLES`, never `gateways` or forbidden tables) | core sandbox sync test + live audit |
| `sbx-seed-demo` | Seed Sandbox demo fixtures | Sandbox fixture / Safe | Lab action calls the `fx-silent-bank` fixture builder through core sandbox functions with explicit fixture ids; no bearer param | `fx-silent-bank` DB test + live rows |
| `sbx-seed-history` | Seed Sandbox payment history | Sandbox fixture / Safe | Lab action creates fixture link then calls `seed_history` with `{count,amountLyd,checklist}` (correct body, count 1..100) | core sandbox write test + live count |
| `sbx-reset-merchant` | Reset one Sandbox merchant | Sandbox fixture / Moderate (confirm `RESET`) | Calls core `/internal/sandbox/merchant/reset` with `{merchantId, confirm:"RESET", checklist}`; binds to the fixture Barka Mobile merchant when `merchantId` is omitted (default params `{}`), rejects malformed/foreign merchant ids; no edge path drift | core reset test + live scoped delete |
| `sbx-reset-global` | Reset all Sandbox merchant data | Sandbox fixture / Destructive (confirm `RESET SANDBOX`) | Calls core `/internal/sandbox/admin/reset` with `{confirm:"RESET SANDBOX", checklist}`; Sandbox plane only | core reset test + live guard |
| `fr-reset-accounts` | Reset Fake Rails accounts | Fake Rails / Moderate | Lab bridge calls Fake Rails control with server-side token, plane SANDBOX explicitly, no user token | Fake Rails test + live accounts count |
| `fr-chaos-preset` | Apply Fake Rails scenario preset | Fake Rails / Safe | Lab bridge runs on Live core and maps only real presets (`healthy`, `clean`, `flaky`, `timeout_on_confirm`, `outage`), real 20 rail codes (lowercase from manifests; default `{railCode:"edfali",preset:"healthy"}`), reset vs preset separate; server token; UI options generated from provider contracts | Fake Rails chaos tests + live scenario reset/apply |
| `fr-generate-statement` | Generate Fake Rails clearing statement | Fake Rails / Safe | Lab bridge runs on Live core and calls Fake Rails control clearing statement endpoint with `{gatewayCode:"edfali",currency:"LYD",format:"csv"}` by default (optional `dateFrom`/`dateTo` default to the fixture business date window); if no unsettled Sandbox clearing row exists it first ensures the fixture `fx-reconcile` Edfali paid transaction exists through the real core/Fake Rails fixture path (never a synthetic row); returns `{statementId, rows, totals, csvBase64, downloadToken}` with `rows > 0`; rejects unknown gateway | Fake Rails statement test + live rows |
| `fr-settle-clearing` | Settle Fake Rails clearing batch | Fake Rails / Safe | Lab bridge runs on Live core and calls control settle with default `{gatewayCode:"edfali",currency:"LYD"}` (or all Sandbox pools when omitted); rejects unknown gateway/rail; after `fr-generate-statement`/`fx-reconcile` it must settle a non-zero row count or return `ok:false code:"NO_CLEARING_ROWS"` with reason; server token | Fake Rails clearing test + live settle |
| `pg-reset-onboarding` | Reset onboarding drafts and KYB revalidations | Sandbox fixture / Moderate (confirm `RESET ONBOARDING`) | Lab action uses `pgw_uat_sandbox`, requires exactly one of `{merchantId}` (strict UUID) or `{allFixtures:true}`. For the fixture merchant set: deletes `kyb_revalidation_requests` with status `OPEN`; sets `join_requests` in `DRAFT`/`IN_REVIEW`/`INFO_REQUESTED`/`PENDING_CHECKER` to `DRAFT` (never touches `APPROVED` or `WITHDRAWN`); deletes `kyb_documents` in `UPLOADED`/`REJECTED`/`EXPIRED` belonging to that merchant; leaves `ACCEPTED` documents for active merchants and never touches append-only tables; audited | DB transaction test on fresh schema + live scoped reset |
| `pg-reset-links-pos` | Reset unused Sandbox links and POS screens | Sandbox fixture / Moderate (confirm `RESET LINKS POS`) | Scope `{applicationId}` or `{merchantId}` or `{allFixtures:true}` (strict UUIDs). Deletes `pos_screens` then `pos_terminals` for the scope; deletes only `payment_links` in that scope with `NOT EXISTS` matching `attempt_groups` or `payment_attempts`, and returns `{deletedPosScreens, deletedPosTerminals, deletedLinks, skippedLinks}`; audited | DB FK test + live safe reset |
| `pg-reset-webhooks-notifs` | Reset Sandbox webhook deliveries and notifications | Sandbox fixture / Moderate (confirm `RESET WEBHOOKS NOTIFS`) | Scope `{merchantId}` or `{allFixtures:true}` (strict UUID). Deletes `merchant_webhook_deliveries` for that merchant; deletes `notifications` for that merchant/recipient; deletes only `inbound_events` rows where `processed_at IS NOT NULL` and `processing_result` is terminal (`PROCESSED`/`DUPLICATE`/`IGNORED`/`FAILED`), never unprocessed (`processed_at IS NULL`) or currently claimed (`claimed_at IS NOT NULL`); audited | DB test + live scoped reset |
| `pg-reset-jobs-inquiries` | Reset completed Sandbox background jobs and inquiry schedules | Sandbox fixture / Moderate (confirm `RESET JOBS INQUIRIES`) | Scope `{merchantId}` or `{allFixtures:true}` (strict UUID). Deletes only `background_jobs` in terminal states (`SUCCEEDED`/`FAILED`) linked to the scope; deletes `gateway_inquiry_schedules` for fixture attempts/scope that are not due in future; deletes `deadline_stages` for fixture cases/attempts; never deletes `QUEUED`/`RUNNING` jobs; returns per-table counts; audited | DB status test + live reset |
| `pg-reset-academy-progress` | Reset Sandbox Academy progress and certificates | Sandbox fixture / Moderate (confirm `RESET ACADEMY PROGRESS`) | Scope `{userId}` (strict UUID) or `{allFixtures:true}`. Sets `users.academy_progress_json = '{}'::jsonb` for the selected fixture learner and deletes `academy_certificates` for that user only; never touches nonexistent tables; audited | DB test + live learner proof |
| `pg-reset-full-sandbox-db` | Rebuild the Sandbox database from scratch | Sandbox destructive (confirm `REBUILD FULL SANDBOX DB`) | Async lab job on the Sandbox core uses the deploy-provisioned `UAT_LAB_SANDBOX_ADMIN_DATABASE_URL` (owner of `payment_gateway_sandbox` only), checks `current_database() = 'payment_gateway_sandbox'` and plane `SANDBOX`, terminates other Sandbox DB sessions, drops and recreates schema `public`, runs the embedded migrations, seeds base + 20 Sandbox providers + demo fixture, verifies schema version 54 and 20 providers, and records a completion row; refuses any non-Sandbox DB and never returns `ok:true` for guidance; progress is polled through `GET /api/test-bench/jobs/:id` | DB test on scratch Sandbox + live guard (destructive gate with explicit consent) |

The canonical 52-action registry (id, label, description, scope, plane, risk, confirmPhrase, paramsSchema, defaultParams, timeoutMs, stationId) is `design/16-uat-redesign/1214/action-registry.md`; WP-01, WP-02 and gate-03 must implement and validate that table exactly.

Also add the **25 fixture actions** (`fx-*` from `screens/README.md` §4) visible in Test Bench under `Test fixtures`: `fx-auth-user`, `fx-staff-access`, `fx-settings`, `fx-onboarding`, `fx-workspace`, `fx-provider-sandbox`, `fx-checkout-link`, `fx-silent-bank`, `fx-refund-payment`, `fx-dispute-payment`, `fx-dispute-resolve-lost`, `fx-reconcile`, `fx-ledger-entry`, `fx-pricing`, `fx-cashout`, `fx-governance`, `fx-aml`, `fx-report`, `fx-sandbox`, `fx-evolution`, `fx-backup-status`, `fx-vault`, `fx-monitor`, `fx-monitor-resolve`, `fx-academy`.
Each fixture action is idempotent, returns token values used by station copy, and is scoped to `created_by=uat_fixture` (or explicit fixture ids). Live fixtures use testing-server emulated providers only; no production writes possible (deploy guard).

**Action planes (exact descriptor field `plane`; see §3.1):**
- `LIVE`: `cli-verify-transcripts`, `cli-verify-route-inventory`, `cli-verify-golden`, `cli-verify-codegen`, `cli-verify-companion`, `cli-live-shadow-smoke`, `cli-evolution-e2e`, `cli-pgctl-sandbox-sync`, `fx-auth-user`, `fx-staff-access`, `fx-settings`, `fx-onboarding`, `fx-workspace`, `fx-cashout`, `fx-aml`, `fx-evolution`, `fx-backup-status`, `fx-vault`, `fx-monitor`, `fx-monitor-resolve`, `fx-academy`.
- `SANDBOX`: `cli-seed-sandbox-providers`, `cli-seed-case-showcase`, `cli-seed-synthetic-compact`, `sbx-seed-demo`, `sbx-seed-history`, `sbx-reset-merchant`, `sbx-reset-global`, `pg-reset-onboarding`, `pg-reset-links-pos`, `pg-reset-webhooks-notifs`, `pg-reset-jobs-inquiries`, `pg-reset-academy-progress`, `pg-reset-full-sandbox-db`, `fx-provider-sandbox`, `fx-checkout-link`, `fx-silent-bank`, `fx-refund-payment`, `fx-dispute-payment`, `fx-dispute-resolve-lost`, `fx-reconcile`, `fx-ledger-entry`, `fx-pricing`, `fx-governance`, `fx-report`, `fx-sandbox`.
- `BOTH`: `cli-dev-users`, `cli-db-seed`. (Live core creates/resets Live accounts and seeds Live base data; Sandbox core creates/resets Sandbox accounts including `uat-finance@pg.local` and seeds Sandbox base data; merged `ok:true` only when both pass.)
- `FAKE_RAILS`: `fr-reset-accounts`, `fr-chaos-preset`, `fr-generate-statement`, `fr-settle-clearing` (executed by Sandbox core, which holds the Fake Rails control token; Fake Rails control calls explicitly use the `SANDBOX` namespace).

**Default parameters (exact `defaultParams`; schema-valid so Test Bench Preview works without a pasted secret):** `{}` for every action with no declared parameters; `sbx-seed-demo` `{}`; `sbx-seed-history` `{count:5}`; `sbx-reset-merchant` `{}` (resolves the fixture Barka Mobile merchant); `sbx-reset-global` `{}`; `fr-chaos-preset` `{railCode:"edfali",preset:"healthy"}`; `fr-generate-statement` `{gatewayCode:"edfali",currency:"LYD",format:"csv"}`; `fr-settle-clearing` `{gatewayCode:"edfali",currency:"LYD"}`; `cli-pgctl-sandbox-sync` `{dryRun:true}`; `cli-seed-synthetic-compact` `{profile:"COMPACT"}` (server rejects any other profile); all `pg-reset-*` except full rebuild `{allFixtures:true}`; `pg-reset-full-sandbox-db` `{}`; all `fx-*` fixtures `{}` (including `fx-dispute-resolve-lost`, whose optional `disputeId` is resolved by the action to the latest non-terminal dispute on the bound fixture merchant's `fx-dispute-payment` attempt). Hidden/unknown params are rejected; a secret-named param is rejected `400 SECRET_PARAM_FORBIDDEN` before routing.

### 5.4 Test-server environment fixes included before any station UI
- Fix `pg-uat-studio.service` env/credentials (`plan` §3/§5; WP-01).
- Derive UAT run connection URLs from deployed config (`pgctl/src/service_uat.rs` + `pg-deploy-plan/src/portal.rs`), not `localhost:5101-5104`; write run config/seed default run on deploy; create a test-server run id `run-test-server` idempotently; use `action-registry.md` for the 52-action descriptors and per-capability `blocked-external` reason storage (CAP-046). Existing UAT SQLite stale runs are migrated/removed (no carryover).
- Add Fake Rails nginx `/ready` proxy to `https://127.0.0.1:8447/ready` (same `pg_fake_rails_backend`).
- Test-server preconditions before S-21/S-23: enable `summarize_wal=on` on PostgreSQL and run a fresh full backup + drill (at least 5 minutes before the drill) before the UAT sign-off; keep `pg-mail-sink.service` running when `mail_sink.enabled=true` even when UAT is rebuilt (WP-01 deploy unit fix). Check core leader health: if the live `/health` reports stale leader counters/`WORKER_STALE` noise, record the blocker in `questions.md` and let S-23 return `BLOCKED_ENV` rather than a fake pass.
- Run settings Test connections uses real protocol checks (not TCP-only).
- UAT direct `:5299` binds loopback only; nginx Basic Auth remains; destructive actions are only via lab bridge with confirm phrase + audit; never expose UAT to public internet.

---

## 6. Parity removal (R8) — exact work

### 6.1 UAT Studio (replaced, not carried over)
Delete old `uat-studio/catalog/types.ts` fields `RustParityStatus`, `CheckKind "PARITY"`, `rustParity` on `UatStep`/`TranscriptCoverageItem`, `RustDeviationItem`, `totalRustDeviations`; delete `RUST_DEVIATIONS` and all parity arrays/notes/checks across `catalog/act-*.ts` (all 80 `rustParity` blocks, 63 `PARITY` checks, 47 steps), `catalog/coverage.ts`. Delete old `server/parityRunner.ts` and replace with generic `server/metrics.ts` + `exports.ts` (no `ParityClassification`, `EXPECTED_RUST_501`, `KNOWN_DEVIATION`, `compareRunsParity`). Remove parity UI/CSS/i18n/API types/tests from `web/src/{i18n,api}.ts`, `views/{CoverageView,DashboardView,ExportView,StoryView}.ts`, `test/{catalog,server}.test.ts`. Old UAT catalog/UI is fully replaced by the new Atlas data model; no old act/card/parity code remains. Keep `Compare runs` only as a generic diff of station proof states/defects (no parity terminology) or remove it entirely; if kept, use neutral labels only.

### 6.2 Repo-wide parity artifacts
Execute the parity inventory in `audit.md` §5.2 and the system-mapper inventory:
- **Delete outright:** `backend-rs/PARITY.md`; `backend-rs/tests/parity/**`; `backend-rs/tests/parity-fixtures/**` (after replacing the planner fixture under `crates/pg-deploy-plan/tests/fixtures/`); `backend-rs/crates/pg-upstream/src/shadow.rs` plus its `lib.rs` module export and tests; parity-ledger parsing in `bins/pgctl/src/{cutover.rs,commands_cutover.rs,cutover/**}` (`ParitySummary`, the `--parity-ledger` flag/field, `PARITY_TODO`/`PARITY_SCAFFOLD` handling and tests) while keeping the historical read-only cutover commands compiling; parity-ledger hooks/wording in `backend-rs/tools/live/{collection.ts,run.ts,README.md,lib/http-client.ts}` while keeping the live smoke tool; the parity-only UAT files listed in §6.1 (deleted by WP-04).
- **Route inventory and policy (Rust-owned):** rename `bins/core-rs/tests/inventory_parity.rs` to `bins/core-rs/tests/route_inventory.rs`, assert the committed 679-route `routes-policy.json` after WP-01 (672 routes plus the 7 `/internal/uat/*` routes), delete the `EVOLUTION_ROUTE_ADDITIONS` allowlist and all comparisons to TypeScript files; the test asserts `mounted_routes()` equals the committed `routes-policy.json`, has no duplicate keys, non-empty `origin`, and exact counts per channel/method. Rename `pg_http::Policy.ts_origin` to `origin`, the JSON key `tsOrigin` to `origin`, and update `core-rs/src/routes/mod.rs` (`ExportedPolicy`), `shell.rs` test JSON, `pg-http/src/policy.rs` tests/comments, and `checkout-edge/src/routes.rs` (`origin()` instead of `ts_origin()`) plus its tests. Normalize route `origin` values from historical `core-back/...`/`design/...` paths to Rust-owned labels so `routes-policy.json` contains no `core-back/`, `.ts:`, or `design/` origin values. Historical source comments and frozen golden-vector input bytes are not parity UI/docs/tests and stay unchanged except the provenance files explicitly listed in WP-05. Regenerate `routes-policy.json` with `cargo run -q -p core-rs -- routes export --out backend-rs/bins/core-rs/routes-policy.json`. Rewrite `tests/golden-vectors/route-inventory/routes.json` as a minimal Rust-owned snapshot `[{"method","fullPath"}]` generated from `routes-policy.json`, removing the TS `file`, `line`, `guards`, `bodyLimit`, `tsOrigin`, `mountChain` fields; update `core-rs/src/routes/{sandbox/tests.rs,admin_extras/tests.rs,merchant.rs,admin_system.rs}` tests to drop TS-origin/file assertions and compare `sandbox`/`merchant`/`admin_extras` paths against the minimal snapshot or `routes-policy.json`. Rewrite `tests/golden-vectors/route-inventory/edge-routes.json` as a minimal Rust-owned snapshot `[{"service","method","fullPath"}]` generated from the three edge route tables (`admin-edge`, `merchant-edge`, `checkout-edge`), update `merchant-edge/tests/inventory.rs`, `admin-edge/src/routes.rs` test, `checkout-edge/tests/routes_served.rs`, `scripts/project-design/build.ts` route-matrix reading, and all edge README/blueprint wording. Keep `env-schemas.json`/`error-codes.json` out of the golden manifest if no Rust test reads them; delete them. Update `tests/golden-vectors/MANIFEST.sha256`.
- **Rewrite/rename as Rust-owned behaviour tests (do not delete coverage):**
  - `crates/pg-deploy-plan/tests/planner_parity.rs` → `planner_projection.rs`; move its expected plan JSON from `backend-rs/tests/parity-fixtures/planner/` to `crates/pg-deploy-plan/tests/fixtures/planner-plan.json`, remove TS provenance text, keep every host/service/DB/backup/port assertion.
  - `crates/pg-guard/tests/resolver_parity.rs` → `resolver_behavior.rs`; keep every routing/ranking case; replace silent skip when the DB is unreachable with `let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is required for resolver_behavior");` so the gate fails instead of skipping.
  - `crates/pg-report-engine/tests/spec_hash_parity.rs` → `spec_hash_golden.rs`; keep every canonicalization/hash value, remove TS wording. Rename test labels in `bins/core-rs/tests/report_transcripts.rs` and `tests/golden-vectors/report-transcripts/manifest.json` from TS/parity provenance to `rust-golden` while keeping the transcript bytes byte-identical.
  - `crates/pg-spec-importer/tests/schema_parity.rs` → `schema_validation.rs`; `transcript_parity.rs` → `transcript_golden.rs`; update `importer.rs`, `materializer.rs`, `golden_spec_schema.rs` comments/fixtures to Rust-owned wording; keep every assertion and snapshot value.
  - `companion-app/tests/crypto-parity.test.ts` → `crypto-behavior.test.ts`; `transform-parity.test.ts` → `transform-behavior.test.ts`; same assertions and Rust golden vectors, no parity wording.
- **Docs:** update `backend-rs/README.md`, `bins/*/{README.md,blueprint.md}`, active `project-design/parts/**` parity claims and `project-design/appendices/*` generated artifacts; append a dated `project-design/TRACKER.md` entry; regenerate with `bun scripts/project-design/build.ts` (never hand-edit generated files); annotate `design/14-rust-port/**` as historical; `docs/reports/round3*`/`round4*` are historical evidence and remain but no current UAT/README links to them as active.
- **Keep domain parity concepts:** ledger shard parity/balance parity, backup manifest/balance parity, object-storage backup manifest parity, and tests asserting those. Do not remove those terms/tests.

### 6.3 Re-coverage gate
`gates/gate-07-rust-coverage.sh` runs the rewritten Rust test names and passes; `gates/gate-02-static-no-parity.sh` fails if any legacy parity path/token remains in active code/UAT/docs and allows only the domain parity terms in `gates/README.md` §Allowed domain parity terms (`shard parity`, `balance parity`, `manifest parity`, `object-storage backup parity`). The reviewer also runs `rg -n -i 'parity|tsOrigin|ts_origin' ...` over active areas and records every remaining hit and why it is domain parity.

---

## 7. Fixture and data policy

- No real money, no production, no real cards or customer data. Only `deploy/deploy.local.env` local test server; no secrets in any file/screenshot/export/log.
- All test accounts are fixtures with passwords in systemd credentials or chosen by the tester; password never displayed in Atlas.
- Barka Mobile / USB-C charger / 25.000 LYD are synthetic fixtures; flat test fee `1.000 LYD` for S-09/S-10 refunder (`25.000 = 24.000 + 1.000`; partial refund `5.000 = 4.800 + 0.200`). S-13 uses separate fee fixture `2.000 LYD` to prove pricing.
- Every reset/fixture action is scoped to `created_by=uat_fixture` or named fixture IDs; no mutation of other testers’ data, no delete on append-only tables, no direct SQL editing of ledger/audit.
- Seeded multi-year history (Live) is read-only context for dashboards and reports. The fixture table in `screens/README.md` §4 states each fixture's plane. Live test-fixture writes (S-02, S-03, S-04, S-05, S-06, S-14, S-16, S-20, S-22, S-24) run only on this attested testing server and only through the enumerated LIVE-plane fixture actions (`fx-*` Live table) plus `cli-dev-users`/`cli-db-seed`; they use disposable `uat_*`/`Atlas`-prefixed records (or the named test accounts) and never touch production. All other Live mutations are refused `403 LIVE_MUTATION_FORBIDDEN` by the lab bridge. Sandbox fixtures (S-07, S-08, S-09, S-10, S-11, S-12, S-13, S-15, S-17, S-18) run on the separate Sandbox core/database and open the exact `/sandbox/mirror/...` Admin pages or `/portal/sandbox/...` Merchant pages named in their station copy. S-17 uses the Sandbox mirror Reports pages. S-22 object-storage admin is Live-only by product design, so its fixture uses a disposable Live test object. If a station cannot be made safe on Live, it uses Sandbox only.

---

## 8. Glossary (central; definitions used on surface)

These are the canonical plain-language definitions used by stations; the Glossary screen and inline first-use definitions must match them.

| Term | Definition (exact plain copy) |
| :--- | :--- |
| test server | A safe copy of the payment system where no real money moves. |
| Sandbox (test mode) | The separate test core and database for practice; Sandbox links start with `sbx_`. |
| Live | The real production-like plane; on this tested server it uses emulated providers for practice and never moves real money. |
| core | Our main server that holds the money rules, database and encryption keys. |
| edge / web gate | The front-door service that receives browser requests, checks them, and forwards them to the core over mTLS. |
| mutual TLS (mTLS) | Two-way certificate identity check: both sides must show a trusted certificate before talking. |
| PostgreSQL 18 | The only database used by the platform. |
| Redis | Short-lived memory store used for rate limits, cache and live events. |
| certificate | A signed digital identity file proving a service or user is who they claim to be. |
| workspace / PKI | The folder holding the internal certificate authority and service certificates; never put private keys in logs/screenshots. |
| API (endpoint) | A URL a program calls to read or change data. |
| request / response | The message sent to a server and the answer it returns. |
| status code | The number showing a request’s result (for example 200 OK, 201 Created, 400 refused, 401 not signed in, 403 denied, 404 missing, 409 conflict). |
| payment link | A reusable request for money with an amount, currency and fixed single-use setting. |
| hosted checkout | The payment page a customer sees at `/pay/:linkKey`. |
| collection mode | How the customer authorises payment: one-time code, redirect, QR code, app push, card form. |
| renderer | The screen that shows one collection mode. |
| visible rail | A payment company shown at checkout after health, maintenance, amount, currency, scope and fee rules are applied. |
| payment attempt | One customer’s try to pay a payment link. |
| UNKNOWN | We asked the bank to take money and did not get a clear answer; nobody should guess paid or failed. |
| pending message | The checkout message “We are checking your payment with your bank. Do not pay again.” |
| bank reply / inquiry | A read-only question from our core to the bank asking what happened to a payment; it cannot move money. |
| late approval | The bank accepted a payment after our request timed out. |
| operator case | A staff to-do item that points to a payment needing attention and shows the next action. |
| ledger | Our balanced money book; every movement is written on at least two sides that must add up to the same total. |
| journal entry | One balanced record of a money movement; its lines are the two or more sides. |
| debit / credit | The two sides of a ledger movement whose totals must be equal. |
| merchant wallet | The account in our books that shows what a merchant is owed. |
| clearing | The bank’s process of settling the money it collected on our behalf. |
| statement | The bank’s own list of payments and refunds it paid or received. |
| reconciliation | Comparing every bank statement line with our records; a break opens a case for a person to review. |
| settlement | Moving cleared money from the gateway clearing account to the right account. |
| refund | Sending part or all of a paid amount back to the customer. |
| partial refund | Refunding less than the full paid amount; the rest stays refundable. |
| adjustment | A staff-made money change; refunds need a second approver (maker-checker). |
| dispute / chargeback | A customer’s bank asking us to return money; evidence must be uploaded and a decision recorded. |
| maker-checker (four-eyes) | One person proposes a risky change and a different person must approve it; the server rejects self-approval. |
| role / authority | A role is a saved bundle of permissions; an authority is one named permission. |
| invitation | A one-use link that lets a new staff member set their own password; they remain inactive until a second person approves activation. |
| MFA | A second proof of identity: a 6-digit code sent to the account’s e-mail after the password. |
| session | The short-lived proof that you signed in; signing out revokes it. |
| CSRF | A browser attack where another site sends a signed-in request; a token/cookie check blocks it. |
| API token | A secret key that lets a server call the merchant API without a browser login; only a hash is stored. |
| webhook | An HTTPS call our core makes to a merchant’s server when something happens; it is signed so the receiver can verify it. |
| outbox | A queue of messages written with a business change and delivered later by a worker. |
| background job | A durable task run later by a worker; it can retry and is tracked. |
| worker | A background loop inside the core that processes queues, deadlines, imports and maintenance. |
| platform monitor | A worker that checks 14 platform conditions and opens/resolves keyed operator cases. |
| clock/SLA (business hours) | A deadline counted in `Africa/Tripoli` working hours and days off. |
| AML | Anti-money-laundering checks for suspicious payments and watchlist matches. |
| AML_HOLD | A successful payment whose money is kept in escrow until a second AML officer releases or rejects it. |
| confidential AML case | A case only staff with the confidential authority may read; others see a neutral denial (anti-tipping-off). |
| regulatory report | A formal return for the Libyan central bank; baseline schemas are PROVISIONAL and cannot be filed. |
| provisional schema | A baseline report format awaiting official CBL confirmation; filing is refused. |
| report spec | A written definition of datasets, columns, filters, sections, chrome; verified and executed read-only. |
| chrome | The page header/footer around a report. |
| merchant scope | Every merchant report query is forced to the signed-in merchant’s own rows. |
| Paged.js | The browser library that lays the report into A4 pages for preview and browser print/PDF. |
| PII | Personal identifiable information such as name, phone, e-mail, payout details; shown only to authorised viewers. |
| encryption at rest | Files are scrambled on disk so a stolen file cannot be read without the key. |
| object vault | The encrypted store for files such as KYB documents, evidence, report assets and templates. |
| KEK | Key-encryption key that unlocks the per-file data keys. |
| legal hold | A hold that prevents deletion of a stored object for a legal case. |
| gc / trash | Removing expired unheld objects to reclaim space; held objects are skipped. |
| quarantine | Holding a suspicious file after the antivirus scan rejects it. |
| backup | A protected copy that can rebuild the platform after loss. |
| full / delta backup | A copy of everything; a delta copies changes since the last full. |
| WAL | PostgreSQL’s stream of every committed change used for point-in-time recovery. |
| restore drill | A real restore into isolated scratch databases that checks double-entry, shard parity, audit chain and object manifest/decryption. |
| provider / gateway | A payment company we connect to. |
| rail / route | A rail is how a customer sees a provider; a route decides which rail is used for a payment and its health. |
| credential set | Write-only API keys for a provider; you can replace them but never read them back. |
| go-live gate | A mandatory check before a gateway version can be approved. |
| circuit breaker / health | Automatic state from route outcomes: HEALTHY, DEGRADED, OPEN_BREAKER; unhealthy routes are hidden from checkout. |
| commission profile | The platform fee rule: flat or percentage, min/max and rounding. |
| velocity rule | A limit on payment count/amount in a time window. |
| cash-out | A merchant moving money from its platform wallet to its verified bank account. |
| feature flag | A named switch that can be on/off by plane, merchant, percentage or time window. |
| worker control | Pause/resume or dry-run of a background worker; money-critical changes require approval. |
| config registry | Versioned runtime settings resolved by scope with history and rollback. |
| Sandbox sync | Copying only allowlisted reference tables from Live to Sandbox; sensitive/ledger/audit tables are never copied. |
| event feed | Ordered payment events returned with a cursor for external API consumers. |
| JWKS | The public key set used to verify Ed25519 session signatures. |
| API token v2 | A scoped API token (`pg_live_...` / `pg_test_...`) with granular scopes. |
| MT940 / camt.053 | Standard bank statement file formats supported for reconciliation (XLSX statement parsing is not available). |
| parity (domain) | Two sides agreeing: ledger shard sum equals journal, backup balance equals database. This is not TS/Rust port parity. |
| Test Bench | The new name for the Data Lab; server-side, scoped, audited test data actions. |
| fixture | Named test data created for UAT (`fx-*`), scoped to `created_by=uat_fixture` or explicit IDs. |
| proof | A server-side read-only assertion over real test-server state that decides whether a station passed. |
| blocked-external | A capability that cannot be exercised without external credentials/hosts; shown with a reason and never counted as passed. |

---

## 9. Work package order, checkpoints and gates

Work packages are in `work-packages/WP-01..WP-11-*.md`, ordered:
1. **WP-01** Test-server Lab Bridge, deploy credentials, Fake Rails `/ready`, run config & environment preconditions.
2. **WP-02** Test Bench UI (all 52 actions: 27 legacy + 25 fixtures) — **Review checkpoint RC-1** (first UI package; complete end-to-end Data Lab slice).
3. **WP-03** Test-server sign-in handoff for Admin, Merchant, Fake Rails.
4. **WP-04** Atlas shell, routing, proof runner UI, first station slice S-09-UNKNOWN — **Review checkpoint RC-2** (first complete station slice; catches design drift before mass stations).
5. **WP-05** Parity removal and Rust re-coverage (repo-wide + UAT old code removal) — **Review checkpoint RC-3**.
6. **WP-06** Route 1 Foundations stations S-01..S-06.
7. **WP-07** Route 2 Payments stations S-07, S-08, S-10, S-11 (S-09 already WP-04) — **Review checkpoint RC-4**.
8. **WP-08** Route 3 Money & Rules stations S-12..S-17.
9. **WP-09** Route 4 Sandbox & Evolution stations S-18, S-19, S-20.
10. **WP-10** Route 5 Operations stations S-21..S-23.
11. **WP-11** Route 6 Learn & Sign-off stations S-24, S-25 + final coverage/export/documentation/live full-run evidence.
Each WP includes its gate commands and expected evidence. Gates scripts live in `gates/` (see `gates/README.md`); the coding agent may not edit them. Run gates against today's code: expected failures are recorded in `gates/README.md` / `reviews/`.

Gates cover: build/typecheck/lint, UAT tests, live Test Bench action execution, live Playwright station walkthrough, static anti-cheat/no-parity/no-manual-pass scan, Rust rewritten parity re-coverage, and cold-reader protocol evidence. `gates/run-all.sh` runs all and prints PASS/FAIL per gate.

---

## 10. Open questions / gates for the user

See `questions.md`. At Gate A: choose concept A/B/C; approve reuse list. At Gate B: approve the design package before commit. Unresolved/unverified items: local test-server scope, environment preconditions (backup `summarize_wal`, Fake Rails `/ready`, core leader stale health), external provider certification blocked, Arabic body copy scope, and any product-behaviour gaps found (XLSX statement parsing unavailable, provisional regulatory filing blocked, no direct `payment.authorized`/`payment.captured` producer) must be confirmed as documented/explicit failure paths rather than hidden.
