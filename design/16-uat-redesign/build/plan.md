# UAT redesign — Phase 3 build plan

**Status:** Phase 3 deliverable, revised after adversarial attack reports 1, 2, 3, 4 and 5; ready
for Gate B approval (fix maps: `build/attack-report-1-fixes.md`, `build/attack-report-2-fixes.md`,
`build/attack-report-3-fixes.md`, `build/attack-report-4-fixes.md`,
`build/attack-report-5-fixes.md`). 17 work packages. **Concept:** L5 “Grow the Machine — The Part
Wall” (Gate A owner decision, 2026-12-23). **Scope:** local test server only
(`deploy/deploy.local.env`, all roles on `127.0.0.1`, never production, never real money).

**How to run this plan.** The Phase 4 builder reads `IMPLEMENT.md` and follows it. The Phase 4
builder executes one work package (WP) at a time in the order below, runs that package's gates,
pastes real output into `tracker.md`, and stops at the owner checkpoint after WP-09. Commits: make
one focused local commit per package only if the owner authorized commits for Phase 4; otherwise
leave the tree for owner review and record the diff summary in `tracker.md` (never commit
secrets, `deploy/deploy.local.env` or gate/SQLite runtime data). If anything in this plan is
unclear or contradicted by the code, the builder writes in `questions.md` and stops that package;
the builder never invents text, never edits this plan or `gates/`, and never weakens a test.

**Owner decisions already recorded (no open owner question blocks Phase 4):**
1. **Concept:** L5 Part Wall only; grafts: definitions on demand + prediction-before-check (L4) and
   one carried 125.0000 LYD payment in Case A (L1). No layout merge.
2. **Arabic scope:** new tutorial body text is **English only**; UAT application chrome,
   navigation, buttons, fold titles and state labels are bilingual **English + Arabic in sync**
   with RTL chrome (`screens/00-shell-navigation.md`, WP-12). This is recorded in
   `project-design/TRACKER.md` by WP-15. Two chrome values intentionally remain Latin/Arabic
   script labels: `brand` = `THE PART WALL` and `languageSwitch` = `English` in Arabic mode
   (`العربية` in English mode); `gate-08` allows exactly those two exceptions.
3. **R8 boundary:** remove all TypeScript-to-Rust migration-parity UI/scripts/docs/tests listed in
   §7; keep money/backup/storage parity, frozen golden fixtures byte-identical, and historical
   append-only TRACKER rows. Arabic follow-up for full tutorial prose is a documented future
   decision, not silently dropped.
4. **Test server:** only `deploy/deploy.local.env` (local single host). No production flags, no
   `--fresh` in Phase 4, no bypass of a missing credential/preflight — `[INPUT_REQUIRED]` stops
   and asks. **UAT fixture credentials do not require new operator secrets:** each of the four
   `uat.*` passwords resolves per key from an explicit `UAT_*_PASSWORD` override when present,
   otherwise the existing `DEV_PASSWORD` secret already in `deploy/deploy.local.env`
   (non-production only; never printed). An explicit override ref that is present but cannot be
   resolved in the secret store is an error naming only the key/ref and never falls back. If
   neither an explicit key nor `DEV_PASSWORD` exists, the builder prints
   `[INPUT_REQUIRED]` and stops. `CHECKOUT_PUBLIC_BASE_URL` is optional; the single shared
   derivation is explicit `checkout.public_base_url` override → otherwise `checkout.public_host`
   when `checkout.ssl` is true or the deployment environment is staging/production → otherwise
   the planned checkout service listener. The local test env (`DEPLOY_ENV=development`,
   `CHECKOUT_DOMAIN=checkout.pg.lan`, `CHECKOUT_SSL=false`, `CHECKOUT_HTTP_PORT=8083`) therefore
   renders `http://127.0.0.1:8083` (never `checkout.pg.lan`/`:5103`); public TLS/staging/production
   uses its public host; `CHECKOUT_PUBLIC_BASE_URL` overrides every case.
5. **Product/Data Lab fixes are in scope** (WP-02..WP-08 and WP-17): server-side credentials, real
   preflight, redaction, AML detail/search, checkout return/status/OTP, Fake Rails `/ready`,
   poll-race fix, and the attempt-detail enum projection, attempt-group success counter and real
   `/transactions?linkId` filter required by the Case A verifiers. Canonical Case B `merchantName`
   is the live Arabic trade name `زينب الغرياني للمواد الغذائية - مصراتة`; the English legal name
   is secondary only.
6. **Verification is read-only server state**; the UAT never signs in the tester, never pays,
   approves, replays or resets product data from step screens. Data Lab is the only mutation
   surface and is preparation-only with its own screens.
7. **Gates are final after Gate B.** They were revised in this Phase 3 pass to close every
   bypass/contradiction in attack reports 1–5 (see §8 and the fix maps); only
   the owner may change a gate after Gate B.

---

## 1. Entry, navigation, progress and reset

**Entry.** Open UAT Studio (`http://127.0.0.1:8448/` with the basic-auth user `uat` and the handed
password on the test server; direct loopback `http://127.0.0.1:5299/` for gates). The first
screen is Home (`/`, H1 `Grow the Machine — The Part Wall`, canonical `ScreenMeta.title` from
`data/steps.md`) with one primary action `Start here: Case A — the bank goes
quiet`, two secondary links (`Then Case B — the confidential file`, `Open A13 — vault & backups`),
the 18 open outlines and the legend in the first screenful at 1440×900 and 390×844.

**Navigation (L5 wall + direct links).**
- Persistent sticky top bar: brand `THE PART WALL`, `You are here: ‹wall caption›` (exact caption
  and `Next` target per screen in `data/steps.md`), nav links `Home`, `Case A`, `Case B`, `All
  areas`, `Data Lab`, `If something goes wrong`, `Help`, `Notes and limits`, `Reset progress`, the
  `Jump to a screen` disclosure (exact list in `screens/00-shell-navigation.md`), language button,
  and a second-line wall strip with `Shop → Payment Gateway → Bank` and 18 `A01`–`A18` direct
  links (collapsed behind `All areas` on phones).
- Home contains the wall with all 18 outlines open and clickable, every area link and both case
  links. Nothing is locked; opening any area first is valid. Every screen has a wall caption and
  a Next path from `data/steps.md`; the last screen (A18) has no Next link.
- Every screen has an address (42 routes in `data/steps.md`): `/`, `/case-a`, `/case-a/1`…`/case-a/7`,
  `/case-b`, `/case-b/0`…`/case-b/4`, `/areas`, `/areas/A01`…`/areas/A18`, `/data-lab`,
  `/data-lab/actions/prepare-case-a`, `/data-lab/actions/reset-case-a`,
  `/data-lab/actions/find-case-b`, `/states`, `/help`, `/reset`, `/notes`. Unknown paths render
  the authored `Not found` block in `screens/00-shell-navigation.md`.
- Direct links work on reload (server SPA fallback for non-`/api` GET). A direct-opened step stands
  alone: its wall caption shows where it sits, its terms are glossed on that screen, and any
  prerequisite shows a one-line reminder with a link to the full explanation/recipe.
- One obvious next action per screen (`Next` after the verifier card); `Back` optional; `Back to
  top` after 400 px scroll focuses the H1.
- Term panel: deterministic gloss rule in `screens/00-shell-navigation.md` (`GLOSS_TEXT`); first
  use of a canonical term per screen shows `word (short meaning)` inline; every occurrence is a
  dotted chip that opens the full meaning + closed `For developers` Rust reference; Escape and
  backdrop close and restore focus; terms inside links never navigate and no `[data-term]` chip is
  ever nested in an anchor.
- No global search box in the UAT chrome. `/help` carries reference sections; the top bar carries
  the authored `Jump to a screen` link list.

**Progress.** The UAT server stores visit marks per browser session in SQLite (`uat_sessions`,
`uat_progress`, `uat_session_state`) keyed by an HttpOnly `uat_sid` cookie. Visiting a screen calls
`POST /api/progress/visit`; completion shows `Progress` and `{visited} of {total} screens visited`
(chrome keys; `total = 42` from `summary.screens`). Progress is **navigation only**: it never
records or displays a pass result; pass/failed/blocked/NOT VERIFIED come only from the live
`POST /api/verify/:checkId` response and are never cached or persisted as a verdict.

**Reset.** `/reset` clears only visit marks for the current session (`POST /api/progress/reset`);
it does not touch product data. Product preparation reset is explicit and separate: Recipe R1
(Merchant portal `Reset my sandbox data` + `Seed demo workspace`), Recipe R4 (restore Edfali
Healthy baseline), and Data Lab `reset-case-a` (fixed Sandbox lab merchant + Edfali baseline,
typed confirmation `RESET CASE A`). Full Sandbox database rebuild is not offered in UAT; the old
`prepare-databases.sh` action and all scoped PostgreSQL resets are removed.

---

## 2. Order of work

Data Lab/server foundations and product fixes come first; then one complete end-to-end slice with
an owner checkpoint; then the remainder. Work-package completion gates below are the only truthful
expectations (a gate not listed as passing may be red until a later package; never weaken it to go
green early).

| Order | Package | Why now | Completion gates (truthful expectations) |
|---|---|---|---|
| 1 | WP-01 UAT server core | every later API/screen depends on it | `cd uat-studio && bun test test/l5-server.test.ts && bun run typecheck`; gate-01/02 static/unit source+test checks (live gate-01/02 checks stay red until WP-03 deploys the new service) |
| 2 | WP-02 Data Lab server actions | R7/I4 first | `cd uat-studio && bun test test/l5-datalab.test.ts && bun run typecheck` (live gate-03 waits for WP-04 deploy) |
| 3 | WP-03 Deploy credentials + accounts | Data Lab and verifiers need server-held identity | core/pgctl/deploy crate tests; local `--update` deploy; live gate-01 and gate-02; health + preflight live (gate-03 waits for WP-04 routes) |
| 4 | WP-04 Read-only verifier engine + catalog | lets every case/area step decide pass/fail from real state | gate-11; rebuild UAT + deploy; live gate-03 passes; gate-04 runs after WP-05..WP-08 + WP-17 deploy |
| 5 | WP-05 Product AML detail/search fix | unblocks honest Case B detail/search | named AML DB tests + source/live deploy check; full gate-05 passes only after WP-08 deploy |
| 6 | WP-06 Product checkout return/status/OTP/reference | unblocks honest Case A screen/status | named checkout tests + source check; deploy core/checkout; front type-checks/tests/builds; full gate-05 after WP-08 |
| 7 | WP-07 Product Fake Rails `/ready` proxy | removes false degraded state | named nginx test; deploy; live `/ready` JSON; full gate-05 after WP-08 |
| 8 | WP-08 Product poll-race fix | Case A premise reproducible | named poll-race tests; deploy core; full gate-05 passes; gate-04 live after WP-17 includes Actions 1–7 + healthy PASS |
| 8b | WP-17 Product attempt projection, group success counter, link filter | Case A attempt verifiers read real fields and link-scoped list | named DB tests; deploy core with WP-05..WP-08; gate-04 live Actions 1–7 passes |
| 9 | WP-09 Complete screen slice: shell, Home, Case A, Data Lab UI, all 18 areas + A13 + states/help/reset/notes | end-to-end slice for owner | build/typecheck/slice tests; gate-01/02 live; owner manual slice review + **OWNER CHECKPOINT** (gate-04 live needs WP-05..08 + WP-17 deployed; gate-07 waits WP-13, gate-08 waits WP-10, gate-09 waits WP-12) |
| 10 | WP-10 Case B screens + lookup | second case after checkpoint | build/typecheck/tests; live gate-04 Case B checks; gate-08 passes |
| 11 | WP-11 Shared controls, copy, mobile, link audit | finishes shared interactions | build/typecheck/tests; gate-08 remains PASS; gate-09 still waits WP-12 Arabic |
| 12 | WP-12 Arabic chrome + RTL + locale | owner Arabic scope in sync | build/typecheck/tests; gate-09 passes (AR/RTL + mobile); gate-08 remains PASS |
| 13 | WP-13 R8 cleanup UAT Studio | removes old acts/parity UI | gate-07 passes; `l5-no-parity.test.ts`; old UAT files absent |
| 14 | WP-14 R8 cleanup backend + Rust replacements | removes parity artifacts after replacements pass | gate-12 passes with scratch test env; workspace fmt/clippy/tests; gate-06 final waits WP-15 design docs/blueprint regeneration |
| 15 | WP-15 Docs, project-design, TRACKER, blueprints, Guide/Companion | documents final state and decisions; deletes `design/14-rust-port/**` and updates source map | gate-06 passes (including project-design build `--check`/check.ts); content/root tests; companion/UAT builds |
| 16 | WP-16 Tests, Playwright config, local deploy, all live gates | integrates and proves on real local stack | all gates 01–09 and 11–12 pass; gate-10 remains red (Phase 5 only) |

**Owner checkpoint after WP-09:** the owner opens the deployed slice: Home → Case A by-hand and
Data Lab → all verifiers → A13 → all area pages + states/help/reset/notes; reviews exact copy,
wall, Data Lab behaviour, progress display and jump menu. At this checkpoint the slice is judged
by build/typecheck/slice unit tests, gate-01, gate-02 live, gate-04 setup/healthy checks after
WP-05..WP-08 + WP-17 are deployed and the live demo; gate-07 stays red until WP-13, gate-08 until
WP-10, gate-09 until WP-12. If the owner
changes a decision, Phase 4 stops and Phase 3 updates the plan; otherwise WP-10..16 proceed.

**Stop-and-ask conditions (any one stops the package and writes `questions.md`):**
a missing prerequisite/secret/preflight/sudo; `[INPUT_REQUIRED]` or `AGENT_BYPASS_FORBIDDEN` from
the deploy engine; a live label contradicts the authored screen text; a verifier endpoint 404s or
its response shape differs from `data/verifiers.md`; a gate fails for a reason outside the package;
a frozen golden file would change; a product test must be weakened; the scratch test
PostgreSQL/Redis helper cannot provision.

---

## 3. Traceability: R1–R9 and I1–I8 → packages and gates

| ID | Requirement / intent | Work packages | How satisfied / gate |
|---|---|---|---|
| R1 | Start from scratch; old acts/cards/wording/layout do not carry over | WP-09, WP-10, WP-11, WP-13 | New `catalog/l5/**`, new SPA, old catalog/server/parity deleted; gate-06/07/08 scan no old strings/files; gate-09 visits all routes |
| R2 | No mid-story; each step stands alone and shows where it sits | WP-09, WP-10, WP-11 | Every screen has exact wall caption/nextPath in metadata, direct path, term glosses, prerequisite reminder; gate-08 checks all 42 metadata rows/hooks; gate-09 direct-loads all routes |
| R3 | Each step says what this is, why, what to do, what happens, passed, if not | WP-09, WP-10, WP-11 | Six-fact action blocks + read-only verifier + If not in every action; gate-08 validates typed six facts/two folds and exact copy of every authored fact, fold, obstacle, recipe, area and verifier expected/failure entry; gate-09 checks six facts rendered on step routes; gate-04 checks verifier results |
| R4 | Two depths: plain surface, engineering detail in folds | WP-09, WP-10, WP-11 | Surface has all required action facts; folds How it works/Proof hold mechanism/proof; gate-08 requires every action/area (including Case B B0 and all six A13 actions) have two authored folds, exact bodies and no invented obstacle copy |
| R5 | No junk/card walls; one obvious next action | WP-09, WP-11 | Single column surface, wall band + sections, one primary Next/Verify; gate-09 layout/overflow/all routes + H1/next/first-screen checks |
| R6 | Whole system, failure paths included | WP-04, WP-09, WP-10, WP-11 | 18 areas + A13 full + Cases A/B + states page; coverage matrix C-01..C-64 honest; gate-08/09 validate content/metadata; gate-04 checks live verifiers |
| R7 | Data Lab works completely on test server | WP-02, WP-03, WP-04, WP-16 | 3 server-side actions with real preflight (gate-03 boots an isolated UAT process without credential env and asserts honest `ok:false` + cached `409 PREFLIGHT_FAILED`), redaction, live E2E gate-03 + verifiers gate-04 (full Case A Actions 1–7 after WP-17); old 27 actions removed (old action 404 check) |
| R8 | Remove TS→Rust migration parity; keep real money parity | WP-13, WP-14, WP-15 | Exact paths removed, six tests/fixture renamed to Rust-owned, replacement tests added, docs/blueprints regenerated; gate-06 banned-path/content scan + gate-12 replacement/behaviour tests; golden manifest untouched |
| R9 | Something new and out of the box that teaches better | WP-09, WP-10, WP-11 | L5 Part Wall (growing shadow wall, pain tags, dashed/solid, brass pin, prediction, terms on demand) selected by owner from distinct concepts; gate-09 checks wall cards/pin/prediction interactions |
| I1 | Assume reader knows nothing | WP-09..12 | Plain-word narrative, textbook terms auto-glossed, no acronym before definition; gate-08 checks all 184 terms match and GLOSS_TEXT rule; gate-09 checks inline gloss/term panel |
| I2 | Complete first; never remove a step/fact for brevity | WP-09..11 | All 18 areas, A13 six actions, Case A seven actions, Case B five steps, exact five-line journal split, all six facts, limits; gate-08 typed content + gate-04 live checks |
| I3 | UAT never acts for tester | WP-01, WP-09..12 | Step screens only nav/folds/terms/copy/prediction/read-only Check now; mutation controls isolated in `/data-lab`; gate-09 **best-effort** DOM hygiene scan on every non-Data-Lab route (not a security boundary; there are no product mutation endpoints in the UAT server outside Data Lab); gate-03 logs redaction; no pass stored locally/server |
| I4 | Both ways: by-hand + Data Lab | WP-02, WP-09, WP-10 | By-hand opens first; Data Lab switch one click away; both end at same ready check; R1–R8 recipes authored once; gate-08 checks recipes/predictions/DATA_LAB_ACTIONS; gate-03/04 live preparation |
| I5 | Concepts differ by content/order/what tester does | WP-09 (L5), Gate A record | L5 selected; no layout merge; grafted teaching disciplines only (definitions on demand, prediction, carried 125 LYD thread) |
| I6 | Whole concept covers home, hard case, unrelated case | WP-09, WP-10, WP-11 | Home teaches; Case A timeout/UNKNOWN/replay; Case B confidential AML three seats; A13 and all areas |
| I7 | Ideas from large pool beyond | Gate A record, WP-09 | L5 from 10 rated forms (shadow board), chosen by owner; plan preserves its identity |
| I8 | Agents follow instructions and wait at gates | All WPs, IMPLEMENT.md, gates | IMPLEMENT enforces one-package order, gate run, tracker output, commit-if-authorized rule, checkpoint stop, questions.md stop; this Phase 3 stops at Gate B |

---

## 4. Architecture of the new UAT Studio

**Runtime.** Same standalone Bun application shipped by `pgctl` (`service_uat.rs`): service
`pg-uat-studio.service`, user `pguat`, working dir `/opt/pg-uat/current/uat-studio`, loopback
`127.0.0.1:5299`, nginx basic-auth vhost `:8448`, state SQLite `/var/lib/pg-uat/uat-studio.sqlite`.
`server/index.ts` resolves the DB path with `resolveDbPath(explicit)` = first trimmed non-empty of
`explicit`, `process.env.UAT_DB_PATH`, else `/var/lib/pg-uat/uat-studio.sqlite`; `main()` calls
`createUatServer()` with no hardcoded/relative default and `/api/health.dbPath` reports it.
Bundle remains `uat-studio/{package.json,server,catalog,dist}` + `scripts/local-mail-sink.py`.
No repository, no `cargo`, no `pgctl`, no shell runner is required or allowed in the UAT unit.
No new runtime dependencies: Bun + `bun:sqlite` + plain DOM SPA built by `Bun.build` (`bun run
build`). UAT is not under `@pg/ui` governance (separate standalone app) but follows readable
contrast, keyboard focus, RTL and no-sideways-scroll rules.

**Server modules (files created/changed in WP-01..04):**
- `server/index.ts` — `createUatServer({port?,hostname?,dbPath?,distDir?})`, `resolveDbPath(explicit?)`
  (explicit → `UAT_DB_PATH` → `/var/lib/pg-uat/uat-studio.sqlite`), Bun.serve dispatch,
  static SPA fallback, loopback bind guard (calls `session.bindGuard`), security headers, route
  registration.
- `server/http.ts` — JSON/error helpers, body caps (64 KiB general, 8 KiB verify, 4 KiB action
  run, 1 KiB preflight), CSP/headers.
- `server/session.ts` — `uat_sid` cookie (HttpOnly, SameSite=Strict, Path=/), per-session random
  CSRF token, `x-pg-uat-csrf` required on POST/PATCH/PUT/DELETE, Host allowlist
  (`UAT_ALLOWED_HOSTS`), Origin/Sec-Fetch-Site same-origin checks, no CORS wildcard, fail closed
  on non-loopback bind unless `UAT_ALLOW_NON_LOOPBACK=true` and allowlisted host (constant/check
  lives here).
- `server/store.ts` — SQLite v2 tables: `uat_schema_meta`, `uat_sessions`, `uat_progress`,
  `uat_session_state`, `uat_verification_logs`, `uat_action_logs` (max+prune 5000 rows oldest),
  WAL mode. No old run/verdict tables are created or read.
- `server/redact.ts` — exact rules in WP-01 (value-only header redaction stopping at whitespace,
  Bearer, `sk_(live|test)_`, `pg_*` tokens, JWTs, query/form assignments beginning with
  `password|token` plus `passwd`/`secret`/`testToken`/`csrfToken`/`authorization`/`x-api-key`/
  `x-pg-csrf`/`databaseUrl`/`DATABASE_URL`/`cookie`/`key`, URL `[?&]key=` secrets, object keys,
  cycles); preserves `userId=1` and public UUIDs/`PA-`/`AML-`/`sbx_` link keys/amounts. Applied
  before any log, SQLite write or response observation.
- `server/credentials.ts` — reads `$CREDENTIALS_DIRECTORY/<UPPERCASE_NAME>` (systemd
  LoadCredential id) then env fallback (value or absolute-file path); never returns secrets to
  HTTP responses/logs.
- `server/product-client.ts` — server-held sessions for exactly four fixed identities
  (`verifier`, `datalab`, `operator`, `caseBOwner`; no `admin`/`merchant` identity and no extra
  credentials), in-memory only; fixed bases (admin edge 4101, merchant edge 4102, checkout edge
  4103), timeouts, redirect refusal, one 401 retry, redacted errors, `readOnly` mode that rejects
  every non-GET/HEAD request (`READ_ONLY_VIOLATION`) for verifier use; Data Lab admin writes use a
  writable `new ProductClient({ identity: "datalab" })` (the `uat.datalab@pg.dev` /
  `UAT_DATA_LAB_PASSWORD` account) and `caseBOwner` uses `UAT_CASE_B_OWNER_PASSWORD`; paths are
  edge paths (`/api/v1/admin/...`, `/api/v1/merchant/...`, `/api/v1/pay/...`), never core
  `/internal/...`.
- `server/datalab/{catalog,preflight,actions}.ts` + `server/routes/datalab.ts` — 3 preparation
  actions and honest preflight (see §6).
- `server/verifiers/{types,registry,case-a,case-b,a13,areas,datalab}.ts` + `server/routes/verify.ts`
  — read-only checks (see §5) using `VERIFIER_SPECS` from `catalog/l5/verifiers.ts`.
- `server/routes/progress.ts` (inside index or separate) — bootstrap/progress/reset.
- `server/i18n` is client-side only; chrome translation table in `catalog/l5/chrome.ts`.

**API surface (final):**
- `GET /api/health` (no session) → `{ok,service:"uat-studio",version:"2.0.0",now,dbPath,schemaVersion:2,summary}`.
- `GET /api/bootstrap` (sets session cookie; creates if absent) → `{csrfToken,locale,progress,summary}`.
- `GET /api/catalog` → `{summary,screens,areas}` (metadata with wallCaption/nextPath; full content
  compiles into the SPA bundle from `catalog/l5`).
- `GET /api/progress`; `POST /api/progress/visit` `{screenId}`; `POST /api/progress/reset`.
- `POST /api/verify/:checkId` body **exactly** `{}` or `{"params":{...}}` (only allowlisted string
  params per `data/verifiers.md`; top-level keys other than `params`, unknown keys or non-string
  values → 400 `INVALID_PARAMS`; missing required param → HTTP 200 `FAILED` with exact reason;
  returns `VerificationResult` shape; logs redacted row). No top-level `linkKey`/`attemptId`/etc.
- `GET /api/verify/catalog` → `{checks:[{checkId,expected[]}]}` from `VERIFIER_SPECS`.
- `GET /api/datalab/actions`; `POST /api/datalab/actions/:id/preflight`;
  `POST /api/datalab/actions/:id/run` `{confirmPhrase?}`; `GET /api/datalab/logs?limit=25`
  (clamp 1..100). Preflight cache is per session + action + server boot (10 min expiry).
  Run result always includes `verification: VerificationResult` and `logId`; workspace counts are
  read back from `GET /api/v1/admin/sandbox/merchants/<id>/overview`.
Every `/api/*` except `/api/health` requires a session cookie; all unsafe methods require the CSRF
header and same-origin; responses carry `Cache-Control: no-store`.

**Client (SPA).** `web/index.html` (external `/app.js` + `/app.css`, meta CSP-compatible),
`web/src/main.ts` bootstrap + router (History API), `views/{shell,home,caseA,caseB,area,dataLab,states,help,reset,notes}.ts`,
`dom.ts` safe DOM creation (`textContent` only), `gloss.ts` deterministic term gloss + fixed term
panel, `verify.ts` fetch wrapper, `i18n.ts` chrome locale + RTL. Exactly authored text comes from
`catalog/l5/**` transcribed from `build/screens/**` and `build/data/**`; the builder writes no
user-facing prose. Prediction selections live only in component state; no pass verdict is stored in
browser storage. Visit marks go only to the server progress API. Stable hooks for gates:
`[data-uat-topbar]`, `[data-uat-wall-strip]`, `[data-wall-band]`, `[data-brass-pin]`,
`[data-wall-area="Axx"]` + `data-card-state`, `[data-jump-menu]`, `[data-uat-locale-toggle]`,
`[data-term]`, `[data-term-panel]`, `[data-prediction]`, `[data-action-id="<id>"]`,
`[data-verify-card]` (with `data-check-id`). Verification-card labelled text inputs and the
authored safe controls (`By hand`, `Data Lab (quick)`, `Use last lookup`) are the only
non-prediction inputs/controls outside Data Lab; `gate-09` enforces that exact DOM policy and
bans forms/selects/textareas/other inputs/mutation controls.

**Storage.** SQLite schema version 2 in the existing DB file path; old tables are ignored; no
product database access from the UAT server (all product state is read/written through product
HTTP APIs with server-held sessions). Progress rows cascade-delete on session; no secrets/tokens/
confidential case field values in any SQLite column; action/verification logs use redacted
summaries.

**Deployment (WP-03).** `pg-deploy-config` adds UAT credential/account/URL fields and keys
(`UAT_*_PASSWORD` optional overrides, `UAT_LAB_MERCHANT_ID`, `UAT_ALLOWED_HOSTS`,
`UAT_PUBLIC_ORIGIN`, plus optional `CHECKOUT_PUBLIC_BASE_URL` in WP-06); each effective UAT
password resolves per key as the explicit `UAT_*_PASSWORD` secret ref when set, otherwise
`admin_bootstrap.dev_password`; an explicit ref present but unresolved in the secret store is an
error naming only key/ref (never falls back); if neither source exists for a key, print
`[INPUT_REQUIRED] Missing DEV_PASSWORD (or explicit UAT_*_PASSWORD) in deploy/deploy.local.env;
the operator must add it.` and stop. `pg-deploy-plan::systemd::credentials_for("pg-uat-studio")`
returns four `Credential::new(id, "pg-uat-studio", file)` entries with uppercase IDs
`UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD`,
`UAT_CASE_B_OWNER_PASSWORD` and paths `/etc/pg/credentials/pg-uat-studio/<lower_file>` (existing
`Credential{id, path}` model unchanged). `service_uat::uat_unit` renders those four
`LoadCredential=` lines plus inline non-secret `Environment=` values from config (no
`EnvironmentFile` and no `/etc/pg/pg-uat-studio/config.env` is created); `service_uat::deploy`
uploads the four password files with `RemoteRunner::upload(path, 0o400, bytes)` (root-owned
0400, sufficient because systemd PID 1 reads the source and mounts a per-service credential
copy); `Actuator` and `credential_upload` are unchanged and there is no UAT `Role`, planner
service, `service_env` branch or `pgctl local up` profile. Orchestration order is 13a Sandbox
providers, 13b testing-live providers, 13c synthetic seed, 13d always-run `seed-uat` with its
own marker `"seed-uat"` (not skipped by the `"uat"` marker; runs on `--fast`/resume when UAT is
enabled and the selected tiers include core/storage/migrate/seed/seed-uat/uat; remote env built
from the same service env + owner migration env + KMS key(s) + four resolved passwords and sent
only on stdin via `db_urls::stdin_env_block`/`STDIN_ENV_PRELUDE` + `run_privileged_with_stdin`),
then 13e UAT Studio + mail sink via `service_uat::deploy(..., &passwords)` (**no tracks**:
`track_body` and the `/api/runs` loop are removed because the v2 server has no `/api/runs`; the
required negative unit test builds its needles with `concat!` so `gate-03`'s whole-file grep over
active source still passes; a non-empty `uat_studio.tracks` config is rejected by validation with
the exact v2-unsupported message). `core-rs admin
seed-uat` creates/updates the four accounts (MFA off) with the exact read-only verifier
authority list in `data/verifiers.md` (all keys validated against the canonical catalogue) and
binds `uat.caseb.owner@uat.local` to the Case B merchant (resolved from the canonical AML case
attempt join, falling back to the canonical merchant UUID; empty DB prints
`CASE_B_MERCHANT_NOT_FOUND` and exits 0 without that user; three strict DB tests cover empty DB,
canonical merchant fixture and full case/attempt join fixture). Effective passwords never require a
new operator secret; production still refuses UAT entirely. No secret is printed, committed or
sent to the browser.

**Arabic chrome / English body.** All chrome labels in `screens/00-shell-navigation.md` (including
progress, reset success, jump menu, not-found, language switch and brand) have EN and AR strings;
`CHROME_AR` is complete from WP-09 and locale switching/RTL wired in WP-12. Locale stored in
`localStorage` key `uat.locale`; `<html lang dir>` switches; chrome/nav RTL mirrors via logical
CSS; tutorial body stays English with `dir="ltr"`. Full Arabic tutorial translation is a
documented follow-up decision.

---

## 5. How the server decides pass/fail from real state

Every behavioural step has one or more read-only verifiers in `data/verifiers.md` (40 ids), exposed
as `POST /api/verify/:checkId`. The server:
1. validates the exact request body (`{}` or `{params}`) and per-check allowlist; resolves the
   verifier id and allowlisted params;
2. calls product HTTP GET endpoints with server-held sessions (verifier, operator, merchant,
   Data Lab) and fixed bases — no browser tokens, no arbitrary URLs, no SQL;
3. compares against the exact authored expected lines in `VERIFIER_SPECS` (transcribed from
   `data/verifiers.md`) and the observed response fields documented there;
4. returns `VerificationResult` with status `PASSED`, `FAILED`, `BLOCKED` (missing credential,
   service unreachable, wrong plane) or `NOT_VERIFIED` (intentionally unprovable on this host),
   non-empty observed, expected and evidence arrays, exact `reason`/`fixHint` strings from
   `data/verifiers.md`, checkedAt and redacted evidence (never triggerReason/reviewerNotes values,
   evidence rows or secret patterns);
5. writes a redacted `uat_verification_logs` row; never stores a pass flag used by the UI as a
   substitute for reading the current result; a reload or new Check now always re-reads.

**Coverage:** every Case A action (initiate, timeout, no-charge, healthy, approve, resolved,
replay), Case B (lookup, reviewer list/detail, operator refusal, merchant row, same-record),
A13 (vault summary, controls, backup overview, delta status, restore drill, limits) and all 18
areas have verifier(s). Case A verifiers depend on WP-17: attempt detail returns non-empty enum
projections (`status`, `env`, `feeBearer`, `settlementTarget`, `providerSource`,
`providerEnvironment`), finalization increments `attemptGroup.successCount` to `1` once per
group (a second success rolls back with HTTP 409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED`), and
`GET /api/v1/admin/transactions?linkId=<uuid>` filters
by the link. `case-a-healthy-scenario` expects the real healthy baseline
(`enabled:true`, `overallFailureChancePercent:0`, `phaseBreakdown.submitFailWeight:40`,
`failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL:14`, latency 20–120 ms). `datalab-case-a-ready`
checks link `status: "PENDING"` and timeout scenario (never a use-count check: the seeded link is
infinite-use with `use_count=1000000`). `case-a-timeout` fails with the exact poll-race reason if
the attempt is `VERIFYING` after the confirm timeout. `find-case-b` selects the fixed canonical
`AML-00021565` case by id/ref (Arabic trade name `زينب الغرياني للمواد الغذائية - مصراتة`; the
English legal name is secondary only) using deterministic search with full-pagination fallback,
never an arbitrary first confidential row. `a13-backup-overview` reads the real WAL fields
(`wal.archiveLagSeconds`, `wal.lagBytes`, `walArchiveHealthy`) with no `?? 0` fallback;
`a13-limits` is `NOT VERIFIED` with the accurate single-host limit reason (deploy control-host
state backup receipt not exposed by any product API; two-host/cross-host/Sandbox-plane drills
unavailable). Area checks use live envelopes: `area-a03` reads `summary.total`, `area-a08` reads
`byDomain` as an array of `{domain,count}`, `area-a02` reads `effectiveHealthState`/`byHealth`,
and targets/counts are reported dynamically. Full table, wrappers, JSON paths, request schema,
redaction rules and exact expected/failure strings: `data/verifiers.md`.

---

## 6. Data Lab: security, redaction, plane guard, root-cause closure

**Only three actions exist** (every old action removed): `prepare-case-a`, `reset-case-a`,
`find-case-b`. Exact pages/copy: `screens/08-data-lab.md`.

**Security model.** Server derives every target from config: Sandbox lab merchant id and Sandbox
pool through the admin edge proxy; Live read-only AML/merchant reads through fixed edge APIs.
No request accepts a URL, database URL, SQL, bearer token, merchant id or arbitrary body from the
browser. Credentials are four systemd `LoadCredential` files installed root-owned 0400 at
`/etc/pg/credentials/pg-uat-studio/<lower_file>` (PID 1 reads them and exposes
`$CREDENTIALS_DIRECTORY/<UPPERCASE_NAME>`); sessions live only in server memory; logs/responses/
SQLite are redacted; `testToken`/`testTokenWarning` returned by seed are dropped before any
return/log. The admin edge still enforces its own Sandbox guards (typed confirmation
`confirm: "RESET"`, filtered checklist codes, authority checks); UAT checks `plane === "SANDBOX"`
before any Sandbox write; a non-SANDBOX response is `BLOCKED` `PLANE_MISMATCH` and nothing is
written. The UAT process never receives a database URL. Loopback bind only; session cookie +
CSRF + Host/Origin checks on every API (WP-01). Typed confirmation phrases (`PREPARE CASE A`,
`RESET CASE A`) plus a passing preflight for **this browser session and action** gate mutations;
the preflight cache is per session + action + server boot (10 min), miss → 400
`PREFLIGHT_REQUIRED`, cached failure → 409 `PREFLIGHT_FAILED`. Preflight is real: credentials
present, admin login, Sandbox plane overview, Fake Rails reachable, API contract probe; any failure
returns `ok:false` with named fix and disables Run. Gate-03 proves the negative path by booting an
isolated live UAT process with `CREDENTIALS_DIRECTORY` and all UAT password env unset and asserting
the exact missing-credential detail plus `409 PREFLIGHT_FAILED` on run. No old CLI/cargo/verification-gate actions, no
browser-pasted tokens, no PostgreSQL resets, no full DB rebuild, no fake green dry-run.

**Root-cause closure traceability (each RC has an executable positive and negative check):**

| RC | Closure behavior | Executable evidence (positive / negative) |
|---|---|---|
| RC-ENV/RC-CLI | No CLI/cargo/DB action; actions are product HTTP from deployed Bun server | gate-03 actions list exactly 3 + old action ids return 404 `ACTION_NOT_FOUND`; WP-02 unit test asserts no request to any host other than configured bases |
| RC-AUTH | Server-held credentials + read-only verifier identity; no browser token/password/URL input | gate-02/03 CSRF/session; WP-02 unit tests missing credential → `ok:false`, `readSecret` exact lookup; WP-03 DB test asserts verifier authorities all exist in catalogue; gate-04 verifies all calls use fixed GETs (no writes) |
| RC-DRY | Real preflight with five negative-capable checks; Run disabled; no hardcoded ok | WP-02 unit tests `ok:false` on missing credential, wrong plane, Fake Rails down; gate-03 per-session run without preflight → 400 `PREFLIGHT_REQUIRED`; a failed preflight caches `ok:false` → 409 `PREFLIGHT_FAILED`; gate-09 Run disabled until preflight + phrase |
| RC-CONF | Exact typed phrases never forwarded as boolean; reset uses `confirm:"RESET"` + four checklist codes | gate-03 prepare/reset missing/wrong phrase → 400 `CONFIRMATION_REQUIRED`, correct phrase → 200; WP-02 unit test asserts reset body has `confirm:"RESET"` and exact checklist array and no boolean confirm; reset response `scenario` and `verification` checked |
| RC-SBX | Fixed lab merchant UUID, exact admin-edge routes, reset+seed+preset+overview sequence | gate-03 prepare twice → different fresh `sbx_` link keys; workspace counts read back 1/1/3/0; no 404 reset branch (WP-02 unit test 404 fails action); gate-03 reset counts + old link FAILED + `datalab-case-a-ready` BLOCKED |
| RC-FR | No direct Fake Rails calls from UAT; presets via admin edge; scenarios read back | gate-03 prepare result scenario 100/100/100 checked against readback; reset result scenario 0/40/14 checked + verification `case-a-healthy-scenario` PASSED; gate-04 healthy FAILED before reset, PASSED after reset |
| RC-PG | All PostgreSQL/scoped reset actions removed; workspace reset only via product Sandbox API with plane check | gate-03 old action route 404 + actions exact 3; WP-02 unit test no SQL modules / no arbitrary target; gate-04/03 no DB URL in browser; UAT process has no DATABASE_URL |
| RC-STACK | Fixed URLs and real pay-summary readiness; no stale TCP probe | gate-03 pay summary readiness via `GET /api/v1/pay/<linkKey>` with exact fields; gate-09 route URLs; WP-02 unit test only configured bases contacted; area-a17/area-a04 live portal/pay checks in gate-04 |
| RC-READY | Fake Rails `/ready` proxied by Nginx; UAT readiness uses scenarios/pay API not `/ready` | gate-05 Nginx unit test + live `https://127.0.0.1:8447/ready` 200 JSON `ready:true`; gate-03/04 use scenarios/overview/pay summary |
| Log secret leak | Redaction before response, summary and SQLite write; testToken dropped; confidential values excluded | gate-02 full redaction matrix; gate-03 logs endpoint raw scan + WP-02 unit test SQLite `select result,summary from uat_action_logs`; gate-03 `find-case-b` raw response excludes trigger/notes/amount/severity; gate-04 raw verification result scan |

---

## 7. Exact R8 removal boundary and Rust replacements

**Remove (WP-13 UAT; WP-14 backend; WP-15 docs/blueprints):**
- UAT Studio: old `catalog/{types,coverage,index,acts-01-04,acts-05-06,act-07-integration,acts-08-11,acts-12-15,act-16-evolution,acts-17-18}.ts`; old `server/{db,dataControl,parityRunner,stackProbe}.ts`; old `web/src/{api,i18n,styles.css,views/{DashboardView,StoryView,DataLabView,CoverageView,ExportView}.ts}` (only obsolete files not reused by new SPA); old `test/{catalog,server}.test.ts`. No parity UI, labels (`PARITY`, `RUST_501`, `DEV-###`, `RustParityStatus`, `RUST-501-SERVER-PDF`), transcript/worker parity fields, parity tab/comparator columns, or old acts remain.
- Backend: `backend-rs/PARITY.md`; `backend-rs/DEVIATIONS.md`; `backend-rs/IMPLEMENTATION_TRACKER.md`; `backend-rs/tests/parity/`; `backend-rs/tests/parity-fixtures/` (after planner fixture relocation); six files `crates/pg-deploy-plan/tests/planner_parity.rs`, `crates/pg-guard/tests/resolver_parity.rs`, `crates/pg-report-engine/tests/spec_hash_parity.rs`, `crates/pg-spec-importer/tests/{schema_parity,transcript_parity}.rs`, `bins/core-rs/tests/inventory_parity.rs`; `bins/pgctl/src/{cutover.rs,commands_cutover.rs,cutover/}` and CLI variant/dispatch (`cli.rs:166-172`, `main.rs:19,32`, `commands.rs:144`); `crates/pg-upstream/src/shadow.rs` and exports (`lib.rs:41,61-66`); `scripts/dev-cutover-to-rust.sh`; `docs/runbooks/dev-cutover-to-rust.md`; `design/14-rust-port/**`; `backend-rs/tools/live` parity ledger/`PARITY_*` names across `collection.ts`, `run.ts`, `lib/{http-client,scratch-db,binaries,redact}.ts`, `README.md` and `evidence.test.ts`.
- Tests: rename six parity test files to Rust-owned contract names with assertions kept:
  `resolver_contract.rs`, `spec_hash_contract.rs`, `schema_issue_contract.rs`,
  `transcript_golden.rs`, `planner_expected_plan.rs` (fixtures moved to
  `crates/pg-deploy-plan/tests/fixtures/expected_plan/` with `"generator"` updated), and replace
  `inventory_parity.rs` with `bins/core-rs/tests/route_contract.rs`.
- Comments/READMEs citing `DEVIATIONS.md`/`PARITY.md`/`DEV-###` in active backend source/READMEs
  rewritten to standalone rationale; all 11 generated `blueprint.md` files (7
  `backend-rs/bins/*/blueprint.md` plus `admin-front`, `merchant-front`, `checkout-front`,
  `fake-rails-front` listed by `scripts/project-design/build.ts` `blueprintGroups`) are
  regenerated by WP-15 from the updated `project-design/parts/**` (never hand-edited).
- **Added before deleting:** DB-backed admin + merchant `SERVER_PDF_NOT_CONFIGURED` 501 handler tests
  (`admin_server_pdf_render_mode_returns_501_server_pdf_not_configured` in
  `admin_report_engine/tests.rs`, `merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured`
  in `merchant/report_writes.rs` `db_tests`, both against scratch PostgreSQL under
  `REQUIRE_DB_TESTS=1`); live-PostgreSQL outbox
  read-model projection test `crates/pg-workers/tests/outbox_read_model_pg.rs`
  (`relay_transaction_updates_merchant_and_route_read_models`, asserting exact SQL rows after two
  apply calls, rolling back, asserting zero rows, then printing the exact structured marker
  `OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2`);
  Rust-owned route catalog/policy test
  `bins/core-rs/tests/route_contract.rs`; planner expected-plan fixture/test; renamed contract tests.
- **Keep byte-identical:** `backend-rs/tests/golden-vectors/**` incl. route-inventory JSON and
  `MANIFEST.sha256`; product money/backup/storage parity code/tests (ledger
  `ShardVerifyStatus::Parity`, `pg_ledger_shard_parity_mismatch`, backup
  `balance_parity`/`verify_manifest_parity`, object-storage manifest/drill/escrow, Companion
  simulator parity, `SERVER_PDF` 501 contract); `ImplKind::{Ts,Both}` config parsing and
  `ts_origin`/`tsOrigin` route provenance metadata (active compatibility/provenance; removing them
  would change frozen route-inventory fixtures and 672 policy entries for no product
  behaviour—documented residual boundary, not parity UI/docs/tests); historical append-only
  `project-design/TRACKER.md` rows; `design/16-uat-redesign/**` planning history.
- **Positive guards:** WP-13 UAT string guard test; `gates/gate-06-r8-parity.sh` scans banned paths
  and banned content across backend source/blueprints, UAT source, `docs` and
  `project-design/parts` (excluding frozen/historical allowed paths) and checks replacements/positive
  boundaries; gate-12 runs the Rust replacements plus money/backup parity behaviour tests and
  schema/routes/migrate gates; after WP-15 regenerates parts/blueprints and deletes
  `design/14-rust-port/**`, gate-06 also runs project-design build --check and check.ts.

---

## 8. Gates and acceptance

Scripts live in `design/16-uat-redesign/build/gates/`; each is runnable from the repo root. They were
revised after attack reports 1, 2, 3, 4 and 5 and were re-run on 2026-12-23 against the unmodified
tree (all 12 exited non-zero for the expected missing-implementation reasons; real outputs are in
`tracker.md`). Gates are immutable after Gate B; only the owner may change a gate via a plan
revision. Test DB/Redis for WP-05/WP-14/gate-05/gate-12 is provisioned by
`gates/test-env.sh setup` (scratch PostgreSQL 18 + Redis under `/tmp/opencode/uat-test-env`,
migrations applied, no hardcoded port, writes `/tmp/opencode/uat-test-env/env.sh`). Gate
descriptions were revised for attack report 4 as well (redaction/rows, ProductClient four
identities, seed_uat fixtures/tracks removal, WP-08 HTTP-504 fake, gate-11 scan scope, gate-08
exact limit copy + per-action obstacles + requiredParams, gate-09 best-effort DOM scan, gate-06
all 11 blueprints, gate-12 documented procedural limit) and report 5 (exact `[data-verify-card]`
labelled-input + safe-control DOM policy, canonical `steps.md` title/wallName + Home H1 checks,
`UAT_DB_PATH`/`resolveDbPath` health check, local checkout base-URL/302 loopback derivation, and
canonical Data Lab failure-detail copy).

| Gate | Checks | Today’s expected failure |
|---|---|---|
| `gate-01-server-contract.sh` | new server API/session/CSRF/origin/progress/isolation + `resolveDbPath`/`UAT_DB_PATH` source greps and live `/api/health.dbPath` equals deployed `UAT_DB_PATH` | old server 404 on `/api/bootstrap`, no schemaVersion 2/dbPath |
| `gate-02-security-redaction.sh` | redaction module (incl. sk_/password=/token=/key=), no secret leak, loopback/CSRF matrix | missing `server/redact.ts` |
| `gate-03-datalab-live.sh` | live Data Lab: unit tests, isolated live no-credential process asserting exact full `ok:false` preflight detail + cached `409 PREFLIGHT_FAILED`, `service_uat.rs` whole-file tracks grep after dynamic-token test, 3 actions, per-session cache (`PREFLIGHT_REQUIRED`), deterministic search/pagination `find-case-b`, prepare/repeat/reset, verification field, redaction, confirmations | old server 404 new endpoints |
| `gate-04-verifiers-live.sh` | live 40 verifiers with concrete observed/expected/evidence, accurate `a13-limits` reason, real WAL fields in `a13-backup-overview`, negative probes, full live Case A Actions 1–7 (initiate, timeout, no-charge, healthy, approve, `?format=json` return inquiry success, resolved, replay, attempt enum projection, `attemptGroup.successCount=1`, `/transactions?linkId` one row), healthy FAILED→PASSED after reset | 404 new endpoints |
| `gate-05-product-fixes.sh` | source/old-bug checks + named Rust tests incl. live AML PG tests, local `deploy.local.env` loopback `CHECKOUT_FRONT_BASE_URL` derivation, live `/ready` JSON + live checkout return `?format=json` real known-SUCCEEDED 200 JSON without redirect plus separate 404 JSON error path, and live 302 `Location: http://127.0.0.1:8083/pay/status?...` | old buggy lines / tests missing; live return success path returns 302; 302 Location wrong/host |
| `gate-06-r8-parity.sh` | banned parity paths/content across backend+blueprints+docs+parts+UAT; replacements; positive boundaries; MANIFEST; project-design build --check and check.ts | parity files, UAT strings and generated blueprint/part references present |
| `gate-07-uat-build-tests.sh` | UAT build/typecheck/tests + required new files/non-stub bundle + UI package untouched | new files/tests missing |
| `gate-08-content-conformance.sh` | coverage matrix no blanks/false claims; typed catalog exports, 42 metadata rows, 18 areas with exact `wallName`/`title` vs `data/steps.md` and `data/areas.md` headings (scope parenthetical removed), Home H1 vs `screens/01` and steps title, folds, predictions, recipes, 40 verifier specs incl. exact `params`/`requiredParams` from the allowed-params `?` table, all terms GLOSS, bilingual chrome, per-action exact obstacle lists (7 Case A / 7 Case B / 8 A13), every recipe title/fact, every area field/first action, every verifier expected/failure string, terms and chrome table, plus exact normalized copy for Home limits, `/notes` sections/lines and `/states` statusLines/table/wording/moneyDefectRule (C-63 enforcement) | new catalog missing; authored placeholders/coverage issues |
| `gate-09-browser.sh` | real Chromium: all 42 UAT routes direct load, exact H1, interactions (prediction, jump menu, labelled `[data-verify-card]` text inputs, `By hand`/`Data Lab (quick)` button switch, `Use last lookup` disabled state, Check now, live preflight all-green + Run enabled after exact phrase, separate mocked canonical failed-preflight disabled presentation, reset), DOM hygiene scan across interactive elements on non-Data-Lab routes (links, buttons, labels verified; only labelled `text` inputs inside `[data-verify-card]` and allowlisted safe controls `By hand`, `Data Lab (quick)`, `Use last lookup`; forms/selects/textareas/non-prediction radios/other inputs/onclick/mutation warnings banned; not a security boundary), AR RTL, mobile, no console errors, plus real Checkout portal `/pay/status` route check (mocked `?format=json` success response requires the query flag and renders `Payment Complete`, `Payment Reference`, `Succeeded` badge, close line and `Check status now`) | old UAT page fails title/chrome; old status page misses `?format=json` |
| `gate-10-doit-evidence.sh` | Phase 5 reader evidence: named reader, session-id, attestation, captured-at, cross-check `reader-*.verifications.json` with fresh valid results AND cross-check session-id + ≥5 matching checkId/status/checkedAt rows (<2 s) against UAT SQLite `uat_sessions`/`uat_verification_logs`; procedural named-attestation limit documented | evidence folder absent (Phase 5 gate) |
| `gate-11-verifier-contract.sh` | all verifier modules/verify route/ProductClient read-only static scan (GET helpers only, no `.request(`/write/login/dynamic access, factory constructs 4 literal `readOnly: true` fixed-identity clients, verify route imports/calls registry `runVerifier`, registry uses `requiredParams`), scans `routes/datalab.ts`, `server/datalab/**` and any new server file outside the reviewed infrastructure allowlist for raw fetch/SQL/fs/process/dynamic-import/eval/computed access (static defense-in-depth, not proof), requires the four fixed credential/email mappings, no `/api/runs`, runtime readOnly guard through verifier-context tests, cross-edge `edgeGet` merchant-token surface, smoke/contract tests | verifier module missing |
| `gate-12-r8-replacements.sh` | replacement tests (DB-backed SERVER_PDF 501 handlers against scratch PostgreSQL with `REQUIRE_DB_TESTS=1` asserting real 501/code/no mutation; outbox PG exact structured marker after SQL/rollback assertions with strict local pool + source scans for both read-model tables/rollback; route contract, planner expected, renamed contracts), money/backup parity behaviour tests, schema/migrate/routes gates, frozen MANIFEST | tests missing |

Gate 10 is the **Phase 5 entry gate** (fresh readers produce evidence); it is not a WP completion
gate for Phase 4 and must never be satisfied with fake output. Exact evidence contract: Phase 5
writes at least two `design/16-uat-redesign/phase5-evidence/reader-*.md` files (one per fresh reader
session, written by the reader/facilitator, never by the builder), each with non-empty lines:
`reader: <name> — <date>` (not none/anonymous/bot/agent/builder); `session-id: <12-64 [A-Za-z0-9_-]>`;
`attestation: <facilitator name/date>`; `captured-at: <ISO-8601 UTC>`; `deleted-step: <what the
reader did without the UAT for one step>`; `by-hand-case-a: <result of doing Case A preparation by
hand>`; `datalab-case-a: <result of the Data Lab path>`; `teach-back: <the reader's own
plain-language explanation and answers to three checks>`; `failures: <every issue the reader hit,
or "none — <reason>">`; `verifier-results: <captured VerificationResult statuses>`;
`no-secrets: yes`. Each reader also has a sibling `reader-<same-stem>.verifications.json` file
containing at least five raw `VerificationResult` objects captured from the UAT API (valid
checkIds from the 40, statuses, non-empty observed/expected/evidence, checkedAt within 24 h of
`captured-at`, at least one PASSED, no secret/confidential values). The gate also rejects
placeholder wording and any secret-like value, and cross-checks the evidence against the UAT
server's own SQLite database (`UAT_STUDIO_SQLITE`, default `/var/lib/pg-uat/uat-studio.sqlite`,
read-only): the `session-id` must exist in `uat_sessions` and at least five JSON rows must match
persisted `uat_verification_logs` rows for that session by `check_id`, `status` and `created_at`
within 2 seconds. **Procedural limit (documented, not a cryptographic proof):** an operator-level
actor who controls both the UAT SQLite database and the evidence files can still forge them; the
gate relies on a named human reader and facilitator attestation outside the builder's control,
and the operator owns that outside attestation. The directory does not exist before Phase 5.

---

## 9. Plan self-attack — ambiguities closed (attack reports 1–5 remediation)

Before approval the plan was attacked (attack reports 1, 2, 3, 4 and 5) and revised:
- Exact on-screen text is authored in `screens/**` and `data/**`; all shell labels (including
  progress, reset, jump menu, not-found, language switch, brand) are in the `screens/00` table;
  banned historical strings are not in authored screens; builder transcribes verbatim and
  gate-08 validates typed object values (not comments), all 42 metadata rows, folds, predictions,
  recipes (R1–R8, each six exact facts), verifier specs (40 ids, exact expected and FAILED/blocked
  strings) and all term glosses, plus exact normalized copy conformance against authored
  `screens/**`/`data/**` for every action fact, fold and per-action obstacle list (Case A, Case B
  including B0, all six A13 actions, all 18 area first actions), Home limits, `/notes`
  sections/lines and `/states` statusLines/table/wording/rule; area fields, recipe titles/facts,
  terms and chrome table.
- Canonical Case B `merchantName` is the live Arabic trade name
  `زينب الغرياني للمواد الغذائية - مصراتة` (English legal name `Zainab Al-Ghariani Foodstuffs -
  Misrata` is secondary only, including `WP-02` lookup, `data/verifiers.md`, `data/expected-states.md`,
  `screens/04/05/10`).
- Case A attempt verifiers read the real product contract via WP-17: attempt detail casts enum
  columns to text (`status`, `env`, `feeBearer`, `settlementTarget`, `providerSource`,
  `providerEnvironment`), finalize increments `attemptGroup.successCount` exactly once and rolls
  back a second success with typed 409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED`, and
  `/transactions?linkId` applies a real link filter. Gate-04 now runs
  the complete live Case A Actions 1–7 and checks these fields, success count and link row;
  fake-id negative probes remain negative probes only.
- Every verifier has an id, exact `params`/`requiredParams` allowlist, request body rule, source endpoint(s), JSON
  paths, exact expected lines and exact failure/blocked strings in `data/verifiers.md` and
  `VERIFIER_SPECS`; gates call the live API, require non-empty observed/expected/evidence, exact
  expected equality with catalog, concrete live facts (including numeric WAL fields with no `?? 0`
  fallback), negative probes, the accurate `a13-limits` reason, real area envelopes
  (`summary.total`, `byDomain` array, `effectiveHealthState`/`byHealth`) and full live Case A
  Actions 1–7 after WP-08 + WP-17.
- Data Lab actions, confirmation phrases, preflight checks, per-session cache, request sequences,
  exact result objects (including `verification` and read-back workspace counts), no-404 reset flow
  and deterministic find-case-b canonical selection (search + full-pagination fallback) are fixed;
  gate-03 boots an isolated live UAT process without credential env/`CREDENTIALS_DIRECTORY` and
  asserts the exact failed preflight + cached `409 PREFLIGHT_FAILED`, plus request order/bodies,
  session isolation, redaction in logs/SQLite and old-action 404.
- Every product fix names the file, exact code change and Rust test name; gate-05 fails without the
  source assertions, removes old buggy patterns and runs named passing tests (including live PG
  AML tests) plus the live return `?format=json` success branch on a known SUCCEEDED attempt (HTTP
  200 JSON no redirect) separately from the 404 JSON error path; gate-04 runs the live confirm/
  timeout path and healthy baseline after reset.
- Browser gate uses real Chromium over every route and critical interactions, best-effort
  interactive DOM hygiene scan across all non-Data-Lab routes (not a security boundary),
  wall/pin/prediction/jump-menu/term checks, live passing
  preflight with Run enabled after the exact phrase and a separate mocked failed-preflight disabled
  presentation, Arabic RTL with reset line, mobile checks and no console errors; fails today
  because old UAT lacks The Part Wall.
- R8 lists exact paths, tools/live occurrences, generated blueprint/directory regeneration in WP-15 and
  replacement/behaviour tests; gate-06 scans docs/parts/blueprints and checks all 11 generated
  `blueprint.md` files non-vacuously; gate-12 runs real behavioral
  replacement tests (outbox live-PG test must print its exact structured marker only after SQL
  assertions and rollback; gate-12 checks the exact marker and source presence of both tables and
  rollback) + DB-backed SERVER_PDF 501 handler tests + schema/routes/migrate gates + frozen golden
  manifest; gate-06 runs project-design build --check/check.ts at WP-15.
- **Attack-report-3 closure (full map in `attack-report-3-fixes.md`):**
  - BL-01: exact read-only ProductClient surface: one client per fixed identity with its own
    in-memory session, private `request` transport, `edgeGet(plane, fullPath)` cross-edge GET helper
    (no token parameter; returns status/body for 401/404), `publicGet` on each ProductClient, and
    `ctx.clients = { verifier, datalab, operator, caseBOwner }`; `case-b-merchant-row` uses
    `caseBOwner.edgeGet("admin", "/api/v1/admin/aml/cases/<id>")` (401 `AUTH_INVALID`) and
    `caseBOwner.edgeGet("merchant", ...)` (404 `NOT_FOUND`). Gate-11 enforces static and runtime.
  - BL-02: both `SERVER_PDF` 501 tests are real DB-backed handler tests against the scratch
    PostgreSQL gate-12 provisions (admin test in `admin_report_engine/tests.rs`; merchant test in
    `report_writes.rs` `db_tests`; strict `REQUIRE_DB_TESTS=1` helper), asserting real 501 /
    `SERVER_PDF_NOT_CONFIGURED` / no mutation; no DB-free assumption and no product-logic guard.
  - MJ-01: WP-17 strict DB helpers (`admin_operations/tests.rs::state_or_skip` and
    `pg-flow-engine/tests/adapters_support/mod.rs::test_pool`) panic under `REQUIRE_DB_TESTS=1`
    instead of returning `None`; gate commands export `REQUIRE_DB_TESTS=1` from `test-env.sh`.
  - MJ-02: second group success returns typed 409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED` through
    `StoreError::AttemptGroupAlreadySucceeded` -> `FlowError::attempt_group_already_succeeded`
    mapping (not 500 `STORE_FAILURE`); tests assert status/code/details and rollback.
  - MJ-03: WP-03 `lab_merchant_id: String` default with `uuid.workspace = true` in
    `pg-deploy-config` and `Uuid::parse_str` validation (no schemars UUID feature); `seed-uat`
    refuses production via `CoreConfig::deployment_environment.is_production()`.
  - MJ-04: `CHECKOUT_FRONT_BASE_URL` uses the shared `checkout_front_base_url` derivation
    (explicit `public_base_url` override → `checkout.public_host` with public scheme/port when TLS
    or staging/production → planned checkout service listener; local dev/test plain HTTP renders
    `http://127.0.0.1:8083`, not `checkout.pg.lan`); unit tests cover public host + local env;
    `commands_local.rs` uses the same helper, and gate-05 asserts the live 302 `Location`.
  - MJ-05: gate-11 static scan covers `.request(`, bracket/dynamic access, write helpers, factory
    4× literal `readOnly: true`, verify route factory-only, Data Lab no direct fetch/SQL, and
    tests exercise write rejection through the verifier context (`READ_ONLY_VIOLATION`).
  - MJ-06: gate-09 really loads Checkout portal `/pay/status` with a mocked `?format=json`
    `SUCCEEDED` response and asserts `Payment Complete`, `Payment Reference`, reference,
    `Succeeded` badge, close line and `Check status now`; coverage C-17/C-19/WP-06 cite that exact
    check.
  - m-01..m-05: A01 proof uses real top-level Jobs & Outbox fields; `a13-limits` authored fixed
    `failedReason`/`failedFixHint` validated by gate-08 for all 40; Case B prep card is
    `case-b-lookup` only and B1 has `case-b-reviewer-list`+`case-b-reviewer-detail`; WP-15 test
    name `slot_commit_increments_attempt_group_success_count_once` and all 11 generated blueprints;
    WP-14 outbox test defines its own strict `test_pool()` helper.
- Credentials (WP-03): existing `Credential{id,path}`/`Credential::new` model; uppercase
  LoadCredential IDs and lowercase files under `/etc/pg/credentials/pg-uat-studio/`, uploaded as
  root-owned 0400 inside `service_uat::deploy` via `RemoteRunner::upload`; inline non-secret
  `Environment=` lines and `LoadCredential=` in the unit (no `EnvironmentFile`/`config.env`, no
  `pgctl local up`/role/planner/service_env change); effective UAT passwords resolve per key from
  explicit `UAT_*_PASSWORD` refs or existing `DEV_PASSWORD` (non-production), with present but
  unresolved explicit refs an error and no fallback; `[INPUT_REQUIRED]` only when neither source
  exists; never print or invent secrets. Orchestration order 13a providers, 13b testing-live
  providers, 13c synthetic seed, 13d always-run `seed-uat` (own marker, stdin-only remote env),
  13e UAT Studio + mail sink (no tracks; `/api/runs` loop removed and non-empty
  `UAT_STUDIO_TRACKS` rejected).
- Test DB/Redis is provisioned by `gates/test-env.sh` with exact documented commands; no hardcoded
  cluster URL/port and no silent skip.
- Snapshot counts/timestamps in screens are point-in-time illustrations (note added to screens/06
  and screens/10); gate-04/09 assert structural/live facts and report observed numbers, never
  hard-coded stale counts aside from explicit zero invariants. Gate-10 is procedural beyond its
  SQLite row cross-check (documented above). m-05 residual: the outbox live-PG test body is still
  builder-authored; gate-12 requires the exact structured marker after SQL assertions/rollback and
  source scans, accepting that a malicious builder controlling the test body could still fake it;
  this procedural limit is now stated explicitly in coverage C-62 and WP-16 alongside gate-10's
  limit.
- **Attack-report-4 closure (full map in `attack-report-4-fixes.md`):** WP-01 redaction rules are
  value-only headers stopping at whitespace (preserve `userId=1`) with `cookie=`/bare `key=`
  assignments and literal `password|token` static-grep compatibility plus the exact gate-02 matrix
  unit test; WP-03 has three strict `seed_uat_db` tests with exact fixtures (empty DB fallback,
  canonical merchant row, full case/attempt join graph) and removes `track_body` + the `/api/runs`
  tracks loop with non-empty-tracks validation rejection; WP-02/WP-03 define exactly four
  identities/credentials (no `admin`/`merchant` identity, no extra keys; Data Lab writes use
  `datalab`/`UAT_DATA_LAB_PASSWORD`, Case B merchant uses `caseBOwner`; `DEV_PASSWORD` is only
  the deploy-time fallback filling the same four LoadCredential files); WP-08's new test models
  the live HTTP 504 response missing required outputs (producing `MISSING_REQUIRED_OUTPUT: status,
  provider_reference`), not `EgressError::timeout()`; WP-17 specs the exact FK-valid attempt
  fixture helper/cleanup and derives assertions from inserted rows; gate-11 scans
  `routes/datalab.ts`, all new server files and process/fs/dynamic-import/computed bypasses;
  gate-08 enforces exact Home limits, `/notes` sections/lines and `/states`
  statusLines/table/wording/rule, exact `requiredParams`, and per-action obstacle lists authored
  inside `screens/03/05/06`; minors: Home controls copy removes prediction/switches/verifier,
  `VerifierSpec.requiredParams` + `PARAMS_BY_CHECK` encode optional `?`, gate-09 scans all
  non-Data-Lab interactive elements as best-effort hygiene, gate-06 checks all 11 blueprints
  non-vacuously, and gate-12's procedural limit is documented in C-62/WP-16.
- **Attack-report-5 closure (full map in `attack-report-5-fixes.md`):**
  - BLK-01: gate-09 DOM policy now permits exactly labelled `input[type=text]` inside
    `[data-verify-card]` and allowlists authored safe buttons `By hand`, `Data Lab (quick)`,
    `Use last lookup` (removes the undocumented `data-allowed-control` escape); still bans
    `<form>`, `<select>`, `<textarea>`, non-prediction radio/checkbox, password/file/number/other
    inputs, inline `onclick` and mutation controls. Screens/00 authors the shared verify-card
    labels/controls and switch buttons; WP-09/10 require the hook/labels/disabled lookup button;
    gate-09 tests `/case-a` labelled input + `By hand` and `/case-b/1` `Case id` inputs + disabled
    `Use last lookup`.
  - BLK-02: `data/steps.md` is the single canonical title/H1 source (Home title = H1 `Grow the
    Machine — The Part Wall`; area `title`/`wallName` = heading with trailing parenthetical scope
    descriptor removed); `data/areas.md`, `screens/00/01/02/04/06/07`, WP-01/09 and gate-08 agree;
    gate-08 adds Home H1 vs `screens/01` + steps and all-18 area `wallName`/`title` comparisons
    against `data/steps.md` and `data/areas.md` headings.
  - MJ-01: WP-01 specifies `resolveDbPath(explicit)` = `explicit` → `UAT_DB_PATH` → `/var/lib/pg-uat/uat-studio.sqlite`
    and `createUatServer`/`main` use it with unit tests; gate-01 checks source and live
    `/api/health.dbPath`.
  - MJ-02: shared checkout front base derivation (above) fixes local `deploy.local.env`
    `checkout.pg.lan`/`:5103` contradictions in WP-06/service_env/commands_local/tests/gate-05;
    gate-05 asserts live 302 `Location: http://127.0.0.1:8083/pay/status?...`.
  - MJ-03: WP-03's required `v2_deploy_has_no_tracks_api_calls` test builds forbidden needles via
    `concat!` so gate-03's whole-file grep passes after removal without weakening the grep.
  - MJ-04: Data Lab preflight failure detail strings are canonical full sentences (fix included in
    `detail`, no separate fix field/mapping) across `screens/08/09`, WP-02 (`l5-datalab.test.ts`)
    and gates 03/09; exact mock and isolated-live assertions updated.
- Remaining genuine uncertainty: only live data drift/counts (point-in-time numbers) and a live
  product label/field that differs from current source; the builder reads live values, records
  them, and stops with a question rather than weakening a check. Everything else has one
  prescribed path.
