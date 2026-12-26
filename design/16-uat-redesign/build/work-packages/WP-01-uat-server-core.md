# WP-01 — New UAT server core: session, CSRF, origin safety, SQLite v2, redaction, frozen catalog contract

**Goal:** replace the old unauthenticated UAT server with the new server foundation that every
later package builds on. No product data is touched by this package.

**Requirements / coverage:** R2, R5, I3, I8; C-64 (new UAT foundation). **Depends on:** nothing.

**Read first:** `design/16-uat-redesign/build/plan.md` §5–§8; `screens/00-shell-navigation.md`;
`screens/08-data-lab.md` § “Data Lab API contract”; `data/steps.md`; `data/terms.md`;
`data/verifiers.md`; `uat-studio/server/index.ts` (old); `backend-rs/bins/pgctl/src/service_uat.rs`;
`uat-studio/package.json`.

**Create:**
- `uat-studio/catalog/l5/types.ts` — the complete frozen TypeScript contract below.
- `uat-studio/catalog/l5/verifiers.ts` — temporary `export const VERIFIER_SPECS: Record<string, VerifierSpec> = {};` (WP-04 fills it from `data/verifiers.md`).
- `uat-studio/catalog/l5/index.ts` — temporary exports: `export const SCREENS: ScreenMeta[] = []; export const AREAS: AreaPage[] = []; export const CASE_A_ACTIONS: ActionBlock[] = []; export const CASE_B_ACTIONS: ActionBlock[] = []; export const A13_ACTIONS: ActionBlock[] = []; export const DATA_LAB_ACTIONS: DataLabActionMeta[] = []; export const HOME_CONTENT: HomeContent = EMPTY_HOME; export const HOME_PROMISES: string[] = []; export const TERMS: Term[] = []; export const VERIFIER_IDS: string[] = []; export { VERIFIER_SPECS } from "./verifiers.ts"; export const CHROME_EN: Record<string,string> = {}; export const CHROME_AR: Record<string,string> = {}; export const RECIPES: Recipe[] = []; export const PREDICTIONS: {caseA: Prediction; a13: Prediction; caseB?: Prediction} = {caseA: EMPTY_PREDICTION, a13: EMPTY_PREDICTION}; export const STATES_CONTENT: StatesContent = EMPTY_STATES; export const HELP_CONTENT: HelpContent = EMPTY_HELP; export const NOTES_CONTENT: NotesContent = EMPTY_NOTES; export function GLOSS_TEXT(text: string, seen: Set<string>): GlossNode[] { return [{type:"text", text}]; } export function getCatalogSummary(){ return {screens:0,steps:18,areas:18,actions:3,verifiers:40}; }` (WP-09/10/11 fill these; export names and summary keys are frozen).
- `uat-studio/server/http.ts` — `json(req,data,status=200): Response`, `errorJson(req,status,code,message,details?): Response`, `readJsonBody(req,maxBytes=65536): Promise<unknown>` (rejects `415` on non-JSON and `413` over limit), security headers applied to every response: `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`, `Cache-Control: no-store`, `Content-Security-Policy: default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'`. Never emit `Access-Control-Allow-Origin`.
- `uat-studio/server/redact.ts` — exports `REDACTED = "[REDACTED]"`, `redactString(input: string): string`, `redactValue(input: unknown): unknown`. Exact rules (in this order, then recursive object key checks):
  - header-like values (JS regex `/\b(authorization|cookie|x-api-key|x-pg-csrf):\s*(?:Bearer\s+)?\S+/gi`; value-only, stopping before whitespace so a same-line `userId=1` or subsequent query assignment is not consumed): → `$1: [REDACTED]`;
  - any `Bearer` (`/\bBearer\s+\S+/gi`) → `Bearer [REDACTED]`;
  - any `sk_(live|test)_[A-Za-z0-9]+` → `[REDACTED]`;
  - any `pg_(live|test|sbx)_[A-Za-z0-9_-]+` → `[REDACTED]` (but a raw `sbx_` payment link key used as a public value is preserved when the string is exactly the link key, e.g. `sbx_KG4YmKILT2qFVzCW`, and in paths `/pay/sbx_...`; only `pg_*` tokens are always redacted; the pattern does not match a bare `sbx_` link key);
  - any JWT `eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+` → `[REDACTED]`;
  - query/form assignments `/\b(password|token|passwd|testToken|secret|csrfToken|authorization|x-api-key|x-pg-csrf|databaseUrl|DATABASE_URL|cookie|key)=[^&\s"']+/gi` → `$1=[REDACTED]` (an actual JS RegExp with the `i`/`g` flags — do not write inline `(?i)`, which JS rejects; the alternatives must start with the literal `password|token` so gate-02's static `password\|token` grep matches; `cookie=` and bare `key=` assignments are covered, and `userId=1` is not a listed key and survives);
  - any URL query `/([?&]key=)(?:[A-Fa-f0-9]{16,}|[A-Za-z0-9_\-]{16,}=*)/gi` → `$1[REDACTED]`;
  - recursive object redaction replaces the value of any key whose lowercase name is in the set `password`, `passwd`, `token`, `testtoken`, `secret`, `csrftoken`, `authorization`, `x-api-key`, `x-pg-csrf`, `databaseurl`, `cookie`, `apikey`, `api_key`, `webhooksecret`, `webhook_secret` with `REDACTED`; preserves normal UUIDs, `PA-…` references, `sbx_…` link keys, `AML-…` case refs, amounts. Never throws on cycles (use a WeakSet). `sk_live_…`, `password=`/`token=`, `cookie=sess-…`, bare `key=0123…` and `userId=1` preservation are part of the built-in matrix (not builder-invented). A string value that is not a secret-keyed object field is passed through `redactString`.
- `uat-studio/server/store.ts` — `class UatStore` with `constructor(dbPath: string)`; SQLite via `bun:sqlite`; `PRAGMA journal_mode=WAL`, `PRAGMA foreign_keys=ON`, `PRAGMA user_version=2`; tables exactly:
  - `uat_schema_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL)`
  - `uat_sessions(id TEXT PRIMARY KEY, csrf_token TEXT NOT NULL, created_at TEXT NOT NULL, last_seen_at TEXT NOT NULL)`
  - `uat_progress(session_id TEXT NOT NULL REFERENCES uat_sessions(id) ON DELETE CASCADE, screen_id TEXT NOT NULL, visited_at TEXT NOT NULL, PRIMARY KEY(session_id, screen_id))`
  - `uat_session_state(session_id TEXT PRIMARY KEY REFERENCES uat_sessions(id) ON DELETE CASCADE, last_screen TEXT)`
  - `uat_verification_logs(id TEXT PRIMARY KEY, session_id TEXT NOT NULL, check_id TEXT NOT NULL, status TEXT NOT NULL, observed_json TEXT NOT NULL, created_at TEXT NOT NULL)`
  - `uat_action_logs(id TEXT PRIMARY KEY, session_id TEXT NOT NULL, action_id TEXT NOT NULL, ok INTEGER NOT NULL, result TEXT NOT NULL, summary TEXT NOT NULL, duration_ms INTEGER NOT NULL, created_at TEXT NOT NULL)`
  Methods: `createSession(): {id, csrfToken}` (generate `id` as a 12–64 character URL-safe token from `[A-Za-z0-9_-]`, for example `crypto.randomUUID()`, and `csrfToken` as a 32-byte random URL-safe/hex token), `getSession(id)`, `touchSession(id)`, `visit(sessionId, screenId, nowIso)`, `getProgress(sessionId): {visited:string[], lastScreen:string|null}`, `resetProgress(sessionId)`, `recordVerification(...)` (store `created_at` as `new Date().toISOString()` matching the returned `VerificationResult.checkedAt`; gate-10 cross-checks the persisted row within 2 seconds), `recordAction(...)` (same ISO `created_at`), `listActionLogs(limit=25)` (clamp 1..100; returns newest-first rows each `{id, actionId, result, durationMs, createdAt, summary}` where `result` is `"PASSED"` or `"FAILED"` and `summary` is a redacted string), `close()`. No old `uat_runs`/`step_results`/`check_results`/`defects` tables are created. On first open of an old DB, leave old tables untouched but never read them; `PRAGMA user_version=2`.
- `uat-studio/server/session.ts` — constants `SESSION_COOKIE="uat_sid"`, `CSRF_HEADER="x-pg-uat-csrf"`, `UAT_ALLOW_NON_LOOPBACK_ENV="UAT_ALLOW_NON_LOOPBACK"`; `allowedHosts()` reads `UAT_ALLOWED_HOSTS` (comma list; default `127.0.0.1,localhost,[::1]`); the non-loopback refusal lives **in session.ts**: `bindGuard(host: string): {ok: true} | {ok: false, message: string}` reads `UAT_HOST`/option host and requires loopback (`127.0.0.1`, `::1`, `localhost`) or `UAT_ALLOW_NON_LOOPBACK=true` AND non-empty `UAT_ALLOWED_HOSTS` containing the host; otherwise returns `{ok:false, message:"UAT refuses to bind a non-loopback host without UAT_ALLOW_NON_LOOPBACK=true and UAT_ALLOWED_HOSTS"}`; `index.ts` calls `bindGuard` and exits 2 with that message. `requestHostAllowed(req): boolean` (strip port; case-insensitive); `checkOrigin(req): boolean` (for unsafe methods: if `Sec-Fetch-Site` present must be `same-origin` or `none`; if absent, `Origin` host must match `Host`; no wildcard CORS; never emit `Access-Control-Allow-Origin`); `getOrCreateSession(req, store)`, `requireSession(req, store)`, `requireCsrf(req, session)` compares `x-pg-uat-csrf` with `timingSafeEqual`; `cookieHeader(sessionId, secure=false)` (`HttpOnly; SameSite=Strict; Path=/; Max-Age=2592000`). For all `/api/*` except `GET /api/health`: missing/invalid session → `401 {code:"UAT_SESSION_REQUIRED", message:"Open the UAT Studio page first."}`; unsafe method missing/bad CSRF → `403 {code:"UAT_CSRF_INVALID", message:"Missing or invalid CSRF token."}`; host not allowed → `421 {code:"UAT_HOST_NOT_ALLOWED"}`; cross-site → `403 {code:"UAT_ORIGIN_FORBIDDEN"}`.
- `uat-studio/server/index.ts` — rewrite. Exports `createUatServer(options?: {port?:number; hostname?:string; dbPath?:string; distDir?:string}): UatServerInstance`, `resolveDbPath(explicit?: string): string`, and `if (import.meta.main) main()`. **DB path resolution (canonical):** `resolveDbPath(explicit)` returns the first trimmed non-empty value of `explicit`, `process.env.UAT_DB_PATH`, else `/var/lib/pg-uat/uat-studio.sqlite`; `createUatServer` calls `resolveDbPath(options?.dbPath)` before constructing `UatStore`, and `main()` calls `createUatServer()` with no hardcoded path (so the deployed unit's `UAT_DB_PATH=/var/lib/pg-uat/uat-studio.sqlite` is used under systemd's read-only root; never default to `:memory:` or a relative/cwd path). `/api/health` returns that exact resolved `dbPath`. Keep `UatStore`'s required `constructor(dbPath: string)`. Bind host: env `UAT_HOST` default `127.0.0.1`, validated by `session.bindGuard` (exit 2 on refusal). Port: option → `UAT_PORT` → `PORT` → 5299. Routes in this package:
  - `GET /api/health` (no session) → `200 {ok:true, service:"uat-studio", version:"2.0.0", now:ISO, dbPath: resolvedDbPath, schemaVersion:2, summary:getCatalogSummary()}`.
  - `GET /api/bootstrap` (creates session if missing; sets cookie; not CSRF) → `200 {csrfToken, locale:"en", progress:getProgress(id), summary:getCatalogSummary()}`; touches session.
  - `GET /api/catalog` (session) → `200 {summary:getCatalogSummary(), screens:SCREENS.map(({id,path,title,wallCaption})=>({id,path,title,wallCaption})), areas:AREAS.map(({id,path,title})=>({id,path,title}))}`.
  - `GET /api/progress` (session) → `{visited,lastScreen}`.
  - `POST /api/progress/visit` (session+CSRF) body `{screenId:string}` (1..120 chars) → `{ok:true}`; updates `uat_progress` and `last_screen`.
  - `POST /api/progress/reset` (session+CSRF) → deletes progress + last screen for this session; `{ok:true}`.
  - Route list is exactly those five progress/bootstrap/catalog/health routes plus the WP-02/04 routes (`/api/datalab/*`, `/api/verify/*`) and static SPA. There is **no** `/api/runs` route and no tracks API (WP-03 removes `service_uat`'s tracks loop/`track_body` that called it).
  - Static serving: serve `distDir` (default `<cwd>/dist`, option override) with exact SPA fallback to `index.html` for non-`/api` GET/HEAD; reject `..`, NUL, absolute paths; content types as old `index.ts`; if `dist/index.html` missing return `503 {code:"UAT_SPA_NOT_BUILT", message:"Run bun run build first."}`.
  - Request logging: one line per request `METHOD path -> status duration_ms`; never log bodies, cookies, CSRF, headers with secrets; query strings redacted via `redactString`.
- `uat-studio/test/l5-server.test.ts` — tests with `createUatServer({port:0, dbPath:":memory:"})`: health schema; bootstrap session cookie + csrf; **two independent sessions keep separate progress** (session B cannot see session A's visit; reset A does not clear B); missing session 401; missing/bad CSRF 403; cross-site `Origin: http://evil.example` 403; allowed localhost origin passes; host not allowed 421; progress visit/reset; static fallback; **DB path resolution tests**: `resolveDbPath("/explicit.sqlite") === "/explicit.sqlite"` even with `UAT_DB_PATH` set; `resolveDbPath(undefined)`/empty env with `UAT_DB_PATH` set returns that env value; with `UAT_DB_PATH` unset/empty `resolveDbPath(undefined) === "/var/lib/pg-uat/uat-studio.sqlite"`; one live `createUatServer({port:0})` with `UAT_DB_PATH` set to a temp file path (save/restore env, close server, remove temp file) asserts `GET /api/health` `dbPath` equals that env value; **redaction gate-02 matrix exact input**: `redactString("Authorization: Bearer sk_live_SUPERSECRET123 password=hunter2 token=tok123 cookie=sess-abc userId=1 key=0123456789abcdef0123456789abcdef pg_test_ABCdef123 eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnopqrstuvwxyz")` contains no secret values (`sk_live_SUPERSECRET123`, `hunter2`, `tok123`, `sess-abc`, `0123456789abcdef`, `pg_test_ABCdef123`, `eyJhbGci`) and preserves `userId=1`; public values `PA-MXVMDH1X-9D1A69552A`, `AML-00021565`, UUID, `sbx_KG4YmKILT2qFVzCW`, `/pay/sbx_KG4YmKILT2qFVzCW`, `125.0000` survive; object matrix (`password`, nested `testToken`/`authorization`/`cookie`, `csrfToken`, `apiKey`, `keep:"ok"`) passes; cycle object does not throw; `bindGuard` refuses non-loopback without env and accepts with env + allowed host.
**Change:** `uat-studio/package.json` version `2.0.0`, description `"The Part Wall — UAT Studio for the Payment Gateway Monolith (identity, read-only verifiers, Data Lab preparation)"`.

## Frozen L5 catalog contract (`catalog/l5/types.ts`; gate-08 and gate-09 import these exact names)

```ts
export type FactKey = "where" | "do" | "enter" | "see" | "meaning" | "ifNot";
export type Facts = Record<FactKey, string>;
export type VerificationStatus = "PASSED" | "FAILED" | "BLOCKED" | "NOT_VERIFIED";
export interface VerificationResult {
  checkId: string; status: VerificationStatus; observed: string[]; expected: string[];
  reason: string | null; fixHint: string | null; checkedAt: string;
  evidence: Array<{label: string; target: string; httpStatus: number | null; summary: string}>;
}
export interface VerifierSpec {
  checkId: string; params: string[]; requiredParams: string[]; expected: string[];
  failedReason: string; failedFixHint: string;
  notVerifiedReason?: string; notVerifiedFixHint?: string;
}
export interface Fold { key: "howItWorks" | "proof"; title: string; body: string; }
export interface Prediction { question: string; options: string[]; answer: string; note: string; }
export interface ActionBlock {
  id: string;                 // case-a-1..7, case-b-0..4, a13-1..6
  title: string;
  plate: string | null;       // named plate for case-a-1..7 / a13-1..6; null for case-b-0
  facts: Facts;               // all six non-empty
  folds: Fold[];              // exactly two: key howItWorks + proof, titles How it works / Proof
  obstacles: string[];        // authored obstacles for this action (may be empty for pure step)
  verifierIds: string[];
}
export interface AreaPage {
  id: string;                 // A01..A18
  path: string;               // /areas/A01 .. /areas/A18
  wallName: string;           // canonical name after "A01 — " with the heading's trailing parenthetical scope descriptor removed; equals the area-A01 title in data/steps.md after the id
  title: string;              // exact `${id} — ${wallName}`; equals data/steps.md area-A01 Title (exact)
  wallCaption: string;        // exact from data/steps.md
  redTag: string;
  missingPart: string;
  wallPicture: string;
  surface: string;            // What this part does and how it connects
  firstAction: ActionBlock;   // id `area-aXX-first`, six facts, two folds
  folds: Fold[];              // two folds for the area page (the action's folds are the same two)
  strain: string;             // Where the wall strains
  related: Array<{label: string; href: string}>;
  verifierIds: string[];      // A01–A12/A14–A18: [area-aXX-...]; A13: six a13-* ids
}
export interface Term { term: string; short: string; full: string; ref: string; }
export interface Recipe { id: string; title: string; facts: Facts; }
export interface DataLabActionMeta {
  id: "prepare-case-a" | "reset-case-a" | "find-case-b";
  title: string; plane: string; mutates: boolean; risk: string;
  confirmPhrase: string | null; description: string; replaces: string[];
}
export interface ScreenMeta { id: string; path: string; title: string; wallCaption: string; nextPath: string | null; }
export interface HomeContent {
  eyebrow: string; h1: string; lead: string; primaryCta: string; secondaryCtas: string[];
  legend: string[]; sectionHeadings: string[]; everydayPayment: string[]; howItWorks: string; proof: string;
  whoStandsWhere: Array<{who: string; window: string; sees: string}>; whoStandsWhereNote: string;
  promises: Array<{heading: string; pain: string[]; parts: string; links: Array<{label: string; href: string}>}>;
  wallIntro: string; wallGroups: Array<{heading: string; areas: string[]}>;
  startSection: Array<{label: string; href: string; body: string}>;
  limits: string[]; states: {empty: string; loading: string};
}
export interface StatesContent {
  h1: string; lead: string;
  statusLines: string[];
  states: Array<{label: string; meaning: string; advice: string}>;
  wording: Array<{text: string; fix: string}>;
  moneyDefectRule: string;
}
export interface HelpContent {
  h1: string;
  sections: Array<{title: string; body: string}>;
}
export interface NotesContent {
  h1: string; purpose: string;
  sections: Array<{title: string; lines: string[]}>;
}
export interface GlossNode { type: "text" | "term"; text: string; term?: Term; glossed?: boolean; }
```
`uat-studio/catalog/l5/index.ts` MUST export these constants/functions (frozen names):
- `SCREENS: ScreenMeta[]` — exactly 42 rows from `data/steps.md` in order, matching ids/paths/titles/wallCaptions/nextPaths. `title` is the canonical page H1 for every route (Home `Grow the Machine — The Part Wall`; each area `AXX — <wallName>` from the `area-AXX` row, never with the `data/areas.md` parenthetical scope descriptor).
- `AREAS: AreaPage[]` — length 18 in order A01..A18.
- `CASE_A_ACTIONS: ActionBlock[]` — length 7, ids `case-a-1`..`case-a-7`.
- `CASE_B_ACTIONS: ActionBlock[]` — length 5, ids `case-b-0`..`case-b-4`; B0 `verifierIds` is `[]`.
- `A13_ACTIONS: ActionBlock[]` — length 6, ids `a13-1`..`a13-6`.
- `DATA_LAB_ACTIONS: DataLabActionMeta[]` — length 3, ids in order `prepare-case-a`, `reset-case-a`, `find-case-b`.
- `HOME_CONTENT: HomeContent` — all exact Home copy from `screens/01-home.md` in these typed fields; `HOME_PROMISES: string[]` — length 6, each string contains one exact promise heading (same six as Home).
- `TERMS: Term[]` — every row of `data/terms.md` (184 rows).
- `VERIFIER_IDS: string[]` — the 40 ids in `data/verifiers.md`; `VERIFIER_SPECS: Record<string, VerifierSpec>` — one entry per id with exact `params` (all allowed keys from the params table, in table order, without `?`), `requiredParams` (keys without `?`, in table order; optional keys carry `?` in `data/verifiers.md`), `expected`, and failure strings.
- `RECIPES: Recipe[]` — R1–R8 from `data/recipes.md` (8 entries, each six facts).
- `PREDICTIONS: {caseA, a13, caseB?}` — exact prediction copy from `screens/02`, `06`, and `screens/04`; WP-09 must provide `caseA` and `a13`, WP-10 must add `caseB`; final `index.ts` exports all three with non-empty fields (gate-08 checks).
- `STATES_CONTENT`, `HELP_CONTENT`, `NOTES_CONTENT` — exact copy from `screens/09` and `screens/10` typed above (`STATES_CONTENT.statusLines` is the four exact sentences from “Exact status line rendered for a result” in authored order; `HOME_CONTENT.limits` is the six exact bullets of Section 6 “What this test server cannot prove”; `NOTES_CONTENT.sections` is every authored bold section in order with its exact lines).
- `CHROME_EN: Record<string,string>` and `CHROME_AR: Record<string,string>` — every key/value row of the EN/AR table in `screens/00-shell-navigation.md` (including `brand`, `languageSwitch`, `progressHeading`, `progressVisited`, `progressResetSuccess`, `notFound*`, `jumpToScreen`).
- `GLOSS_TEXT(text: string, seen: Set<string>): GlossNode[]` — re-export from `catalog/l5/gloss.ts` (exact rule in `screens/00-shell-navigation.md`).
- `getCatalogSummary(): {screens:number; steps:number; areas:number; actions:number; verifiers:number}` — returns real counts (`screens: 42`, `steps: 18`, `areas: 18`, `actions: 3`, `verifiers: 40`).
These exports and field names are the contract the gates read; do not rename or wrap them.

**Delete:** `uat-studio/test/server.test.ts` (old API contract). Leave old catalog/server files `db.ts`, `dataControl.ts`, `parityRunner.ts`, `stackProbe.ts` unused for WP-13 deletion; index.ts must not import them.
**Must NOT touch:** product code, schema, deploy files, `build/**`, `catalog` old acts, `screens/**` source text. No mutation endpoints other than progress in this package.

**Gate commands and expected output:**
```bash
cd /home/salem/payment-gateway-monolith/uat-studio
bun test test/l5-server.test.ts
bun run typecheck
cd ..
bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh   # static/server tests and l5-server test pass; live checks remain red until WP-03 deploys the new service
bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh # redaction matrix + static checks pass; live Host/CSRF checks remain red until WP-03 deploys the new service
```
After WP-03 deploys the rebuilt UAT bundle, both gate-01 and gate-02 must be fully green (health schema 2, cookie+CSRF, 401/403/421, progress/session isolation, host guard, redaction + live Host/Origin/CSRF matrix).
**Browser steps:** open `http://127.0.0.1:5299/`; in devtools Network `/api/bootstrap` returns 200 with `csrfToken`, sets HttpOnly `uat_sid`; reload keeps progress; curl `POST /api/progress/reset` without `x-pg-uat-csrf` returns 403.
**Evidence to save:** gate outputs in `tracker.md`; `bun test` summary.
**Stop and ask:** if `bun:sqlite` cannot open an existing old DB read-only or if a required header conflicts with nginx (nginx config change would be WP-03, do not edit it here).
