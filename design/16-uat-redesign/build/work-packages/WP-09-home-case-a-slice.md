# WP-09 — Complete L5 screen slice: shell, Home, Case A, Data Lab UI, all areas (+ A13), states/help/reset/notes — OWNER CHECKPOINT

**Goal:** replace the old SPA with The Part Wall for the full Home → Case A → Data Lab → all 18
area pages (including full A13) slice plus the four reference pages, wired to the real server
verifiers/Data Lab API from WP-01..08. This is the owner checkpoint package. No nav link is
hidden: every link in `screens/00-shell-navigation.md` resolves to a built screen in this slice.

**Requirements / coverage:** R1–R5, R9, I1–I6; C-01–C-63 (screens). **Depends on:** WP-01..08, WP-17
(server + live fixes deployed by WP-03/WP-05..08 + WP-17; if credentials missing, slice works with
`BLOCKED` verifier cards and Data Lab shows the missing credential reason).

**Read first:** `screens/00-shell-navigation.md`, `01-home.md`, `02-case-a-prep.md`,
`03-case-a-walk.md`, `06-a13.md`, `07-areas.md`, `08-data-lab.md`, `09-states.md`,
`10-reset-help-notes.md`; `data/terms.md`, `data/areas.md`, `data/recipes.md`, `data/steps.md`,
`data/verifiers.md`; `uat-studio/web/{build.ts,src/*}` (old shell for build mechanics only).

**Create/Change (all text transcribed verbatim from the authored sources — never paraphrase,
never invent labels or prose):**
- `uat-studio/catalog/l5/terms.ts` — `export const TERMS: Term[]` from every row of `data/terms.md`
  in order (184 rows, fields `term`, `short`, `full`, `ref`).
- `uat-studio/catalog/l5/chrome.ts` — `CHROME_EN` and `CHROME_AR` as exact key→value maps from the
  EN/AR table in `screens/00-shell-navigation.md` (all keys including `brand`, `languageSwitch`,
  `jumpToScreen`, `progressHeading`, `progressVisited`, `progressResetSuccess`, `notFoundHeading`,
  `notFoundBody`, `notFoundBack`). Values are exact; no additional shell text keys.
- `uat-studio/catalog/l5/home.ts` — `HOME_CONTENT: HomeContent` with every exact Home string
  from `screens/01-home.md` (hero, legend, 6 everyday-payment paragraphs, how-it-works/proof
  folds, who-stands-where rows/note, 6 promises with pain tags/parts/links, 18 card entries grouped
  in four bands, start section, limits, loading/empty states) and `HOME_PROMISES` length 6 from the
  six promise headings.
- `uat-studio/catalog/l5/recipes.ts` — `RECIPES: Recipe[]` for R1–R8 from `data/recipes.md` (id,
  title, all six `Facts` strings; each recipe carries all six keys; R1 and R5 are authored as one
  combined six-fact procedure each, so copy them verbatim with no second fact block).
- `uat-studio/catalog/l5/caseA.ts` — exact copy/structure from `screens/02-case-a-prep.md` and
  `03-case-a-walk.md`: `CASE_A_PREDICTION: Prediction`; 7 action blocks with `id` `case-a-1`..7,
  `title`, `plate` (`Pay counter`, `Unknown lamp`, `Twin books`, `Rehearsal stage`,
  `Rehearsal bank hold/approve`, `Inquiry window`, `Idempotency latch`), six `facts`, `folds` with
  exact `How it works` / `Proof` bodies, `obstacles` exact and in order from each action's own
  `**Obstacles for this action:**` list in screens/03 (actions with `none.` get `obstacles: []`;
  all 7 authored bullets are distributed across the actions per that authored source, not a flat
  case-level list), and `verifierIds` per `data/steps.md`; prep surface includes the recipe
  references.
- `uat-studio/catalog/l5/areas.ts` — `AREAS: AreaPage[]` length 18 in A01..A18 order from
  `data/areas.md`, with exact `id`, `path`, `wallName` = the heading name after `AXX — ` with its
  trailing parenthetical scope descriptor removed (e.g. `Engine block & status board`, `Fireproof
  vault & time machine`; never the parenthetical), `title` (`A01 — <wallName>` etc — exactly the
  `area-A01` `Title (exact)` in `data/steps.md`),
  `wallCaption` from `data/steps.md`, `redTag` (unquoted content), `missingPart`, `wallPicture`,
  `surface`, `firstAction` (six facts + two folds + `obstacles: []` because areas.md authors no obstacle bullets; `verifierIds` one area verifier),
  `folds` (same two), `strain`, `related` links, `verifierIds`. A13's `AreaPage` uses the summary
  block from `data/areas.md`; the full A13 walk lives in `a13.ts` and `screens/06-a13.md`.
- `uat-studio/catalog/l5/a13.ts` — `A13_PREDICTION: Prediction`, `A13_ACTIONS: ActionBlock[]`
  length 6 `a13-1`..`a13-6` from `screens/06-a13.md` with exact titles (Action 1..6 headings),
  plates, six facts, exactly two authored folds per action (How it works/Proof, all twelve in
  screens/06), `obstacles` exact and in order from each action's own
  `**Obstacles for this action:**` list in screens/06 (all 8 authored bullets distributed
  verbatim across the actions; actions with `none.` get `obstacles: []`) and verifier ids
  `a13-vault-summary`, `a13-vault-controls`, `a13-backup-overview`,
  `a13-delta-status`, `a13-restore-drill`, `a13-limits`.
- `uat-studio/catalog/l5/datalab.ts` — `DATA_LAB_ACTIONS` exact metadata (ids, titles, plane,
  mutates, risk, confirmPhrase, description, replaces[]) as in `screens/08-data-lab.md` and the
  exact Data Lab page copy blocks.
- `uat-studio/catalog/l5/states.ts` — `STATES_CONTENT` exact from `screens/09-states.md`:
  H1, lead, `statusLines` (the four exact sentences from “Exact status line rendered for a result”
  in authored order), four status table rows (`label` exact `Passed`/`Failed`/`Blocked`/`NOT
  VERIFIED`, exact `meaning` and `advice`), `wording` (every bullet of “Common blocked and failure
  wording (exact, with fixes)” in order: `text` = bold lead without backticks, `fix` = the text
  after the em dash), and `moneyDefectRule` = the exact paragraph under “Money-defect stop rule”.
- `uat-studio/catalog/l5/help.ts` — `HELP_CONTENT` exact H1 and every section title/body from
  `screens/10-reset-help-notes.md`.
- `uat-studio/catalog/l5/notes.ts` — `NOTES_CONTENT` exact H1, purpose and every authored bold
  section in order with its exact lines (`Honest product limits`, `Single-host limits (A13)`,
  `Seed notes`, and `What the tester does with findings` as one line paragraph) from
  `screens/10-reset-help-notes.md` (including the 6-page Academy count and R8 removal line in
  A18's area data).
- `uat-studio/catalog/l5/gloss.ts` — `glossText(text: string, seen: Set<string>): GlossNode[]`
  implementing exactly the deterministic rule in `screens/00-shell-navigation.md` ("Deterministic
  term-gloss rule"): longest-first, case-insensitive ASCII word-boundary matching, exact phrase
  terms with regex metacharacters escaped, first occurrence per screen gets `glossed:true`, later
  occurrences dotted chips, never scans `<a>`/`<button>`/`<code>`/`<pre>`/attributes/fold
  summaries.
- `uat-studio/web/build.ts` — Bun.build entry `web/src/main.ts` → `dist/app.js` (target browser,
  minify true when not `--fast`), copy `web/index.html` + `web/src/styles.css` → `dist/index.html`,
  `dist/app.css`; fail if `dist/index.html` missing; no external CDN/fonts; no inline scripts
  (external `/app.js` only to satisfy CSP `script-src 'self'`).
- `uat-studio/web/index.html` — `<!doctype html><html lang="en" dir="ltr"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>The Part Wall — UAT for the payment gateway</title><link rel="stylesheet" href="/app.css"></head><body><div id="app"></div><script type="module" src="/app.js"></script></body></html>`.
- `uat-studio/web/src/{main.ts,api.ts,router.ts,dom.ts,verify.ts}` +
  `web/src/views/{shell,home,caseA,dataLab,area,states,help,reset,notes}.ts` + `styles.css`:
  - Prediction card root elements carry `data-prediction`; Data Lab action cards carry
    `data-action-id="<id>"`; term chips carry `data-term`; the term panel carries
    `data-term-panel`; clicking any term chip inside a link calls `preventDefault()` and
    `stopPropagation()`; the `/case-a` `Data Lab (quick)` branch (selected by its `<button>`
    switch) renders an anchor to `/data-lab/actions/prepare-case-a`; on Data Lab action pages render the preflight check rows
    (`code` + `label`, status `Not run yet`) on load, and after clicking `Preflight` render the
    heading `Preflight result` and update every row even when `ok:false`.
  - `main.ts` calls `GET /api/bootstrap` first; stores `csrfToken` in memory; renders shell + route
    view; on 401 re-bootstrap once then show the exact message from `screens/00`/`screens/09`;
    calls `POST /api/progress/visit` with `{screenId}` on every screen render; loads
    `GET /api/progress` and renders `Progress` + `{visited} of {total} screens visited` in the
    footer (`total` = `summary.screens` from bootstrap = 42).
  - `router.ts`: History API `pushState`/`popstate`; known paths from `data/steps.md`; unknown
    path renders the authored Not found block from `screens/00-shell-navigation.md`
    (`Not found` / `This address does not match a screen.` / `Back to Home` → `/`); direct load
    works because server SPA fallback serves `index.html`. In this package register the routes
    implemented here: Home, `/case-a`, `/case-a/1..7`, `/areas`, `/areas/A01..A18`, `/data-lab`,
    its three action pages, `/states`, `/help`, `/reset`, `/notes`; WP-10 adds `/case-b` and
    `/case-b/0..4`.
  - `shell.ts`: exact top bar, wall strip (18 A-links + current area caption), jump menu
    (`<details data-jump-menu>` with exact summary `Jump to a screen` and the exact link list from
    `screens/00`), footer links + progress line, `Back to top`, language button placeholder
    `[data-uat-locale-toggle]` rendering `t("languageSwitch")` (English value `العربية` until WP-12
    wires locale switching), mobile `All areas` disclosure. Stable hooks: sticky top bar root
    `<header data-uat-topbar>`; wall strip `[data-uat-wall-strip]` whose 18 A-links carry
    `data-wall-link="Axx"` and `data-wall-state="solid|outline"` (never `data-wall-area`); wall
    band `[data-wall-band]` with current pin `[data-brass-pin]`; Home's 18 area wall cards carry
    `[data-wall-area="Axx"]` (exactly 18 such elements on Home) with
    `data-card-state="solid"` for visited or `"outline"` for unvisited and a red tag element; wall
    card title is `<a href="/areas/Axx">` and card description is a sibling `<p>` containing term
    chips (never nested inside the anchor). The mobile `All areas` disclosure is a `<button>` or
    `<summary>` whose visible text is exactly `All areas`. Back to top is a `<button>` or `<a>`
    with exact visible text `Back to top`. Wall visual CSS: solid/dashed outline per
    `data-card-state`, red tag chip, brass pin marker, no canvas.
  - `home.ts`: exact `HOME_CONTENT` (including all six exact `limits` bullets from Section 6 in
    authored order); `Start here: Case A — the bank goes quiet` link; six
    promises; 18 outlines grouped; limits; **no** prediction card/`Show answer`, **no** `By hand`
    / `Data Lab (quick)` switch, **no** `Check now` verifier and **no** form controls on Home;
    first-screen layout per `screens/01`. Prediction radios (on Case A/Case B/A13 only) are plain
    `<input type="radio">` elements inside the `[data-prediction]` container, not inside a `<form>`.
  - `caseA.ts`: prep switch is two `<button type="button" aria-pressed>` controls `By hand` and
    `Data Lab (quick)` (one branch visible; default `By hand`; never radio inputs/select/form;
    shared markup in `screens/00`) and exists only on `/case-a` (not action pages or A13);
    recipes R1–R4 printed inline (from `RECIPES`); `CASE_A_PREDICTION` radios + `Show answer`
    hiding/revealing `answer` (state local only, never sent to server); each action with all six
    facts; fold `<details>`; verify card component root `[data-verify-card]` with
    `data-check-id="<checkId>"` (never inside `<form>`), one labelled `<input type="text">` per
    allowed param for that check (`Your sbx_ link key` on `/case-a` per screens/02; shared labels
    `Link key`, `Attempt id`, `Reference` from `screens/00` elsewhere; labels via `<label>` or
    `aria-label`, never placeholder-only), a `Check now` button (label `Checking…` while running)
    that calls `POST /api/verify/:checkId` with `{params}` from the inputs and renders exact
    status blocks + observed/expected lists + checkedAt; never stores PASS in
    localStorage/SQLite (only visit via `/api/progress/visit`). `Check now` with empty inputs
    (or omitted optional inputs) must still call the server and render its `FAILED` result. No
    `<select>`, `<textarea>`, password/file/number/submit/button inputs, and no
    radio/checkbox outside `[data-prediction]`.
  - `dataLab.ts`: `/data-lab`, `/data-lab/actions/prepare-case-a`, `/data-lab/actions/reset-case-a`,
    `/data-lab/actions/find-case-b` exact copy; Preflight button → POST preflight, renders the
    exact check labels/details, disables `Run` until `preflight.ok === true` AND the exact
    confirmation phrase (trimmed, case-sensitive) matches; a failed preflight shows the exact red
    line and leaves Run disabled; Run shows result with `verification` read-only block and
    didForYou; logs table; removed-actions fold; copy buttons copy only visible non-secret values
    (clipboard fallback; never a secret); claim form fields use `Pg`-free plain DOM but no raw
    `<select>` is needed.
  - `area.ts`: render all 18 area objects; A13 full view with the `A13_PREDICTION` card
    (`data-prediction`, radios + `Show answer` hiding/revealing the answer) and six actions and
    six verifier cards (`a13-*` allowed params are empty, so no inputs; only `Check now`); each
    other area one verifier card (`area-a04-pay-summary` has the shared labelled `Link key` text
    input; other area checks have no params/inputs); no mutation controls and no prep switch
    buttons (A13 shows only the static not-available note authored in `screens/06`).
  - `states.ts`, `help.ts`, `reset.ts`, `notes.ts`: render exact `STATES_CONTENT`,
    `HELP_CONTENT`, reset page and `NOTES_CONTENT`; `/reset` button calls `POST /api/progress/reset`
    with CSRF and shows `Progress reset. Only visit marks were cleared.`; `/help` includes the
    sections and terms; `/notes` lists all lines.
  - `verify.ts`: fetch wrapper with CSRF header for POST; on `401` shows
    `Open the UAT Studio page first.` state; renders `Checking the real server state…`,
    `PASSED`/`FAILED`/`BLOCKED`/`NOT_VERIFIED` using the exact shared status blocks.
  - `styles.css`: readable contrast light/dark via `prefers-color-scheme`, focus-visible outlines,
    no horizontal scroll at 1440 and 390, sticky top bar ≤ 96 px, no decorative cards/emoji, fold
    styling, term panel fixed accessible (`role="dialog" aria-modal="false"`), wall band diagram
    (CSS/HTML, no canvas required), brass pin indicator, logical CSS properties for RTL. No
    external fonts (system stack).
- Update `uat-studio/catalog/l5/index.ts` to export every frozen name in WP-01's “Frozen L5
  catalog contract” (`SCREENS`, `AREAS`, `CASE_A_ACTIONS`, `CASE_B_ACTIONS`, `A13_ACTIONS`,
  `DATA_LAB_ACTIONS`, `HOME_CONTENT`, `HOME_PROMISES`, `TERMS`, `VERIFIER_IDS`, `VERIFIER_SPECS`,
  `CHROME_EN`, `CHROME_AR`, `RECIPES`, `PREDICTIONS`, `STATES_CONTENT`, `HELP_CONTENT`,
  `NOTES_CONTENT`, `GLOSS_TEXT`, `getCatalogSummary`); `getCatalogSummary()` returns
  `{screens: SCREENS.length, steps: CASE_A_ACTIONS.length + CASE_B_ACTIONS.length + A13_ACTIONS.length, areas: AREAS.length, actions: DATA_LAB_ACTIONS.length, verifiers: VERIFIER_IDS.length}`.
  In this package populate `SCREENS` with the 36 routes implemented here (Home, `/case-a`,
  `/case-a/1..7`, `/areas`, `/areas/A01..A18`, `/data-lab`, three action pages, `/states`,
  `/help`, `/reset`, `/notes`); WP-10 appends the six Case B screens. `PREDICTIONS` exports
  exactly `{caseA: CASE_A_PREDICTION, a13: A13_PREDICTION}` here (no empty-string placeholder;
  `caseB` is omitted until WP-10); WP-10 adds `caseB: CASE_B_PREDICTION` so the final export is the
  complete three-key object `{caseA, caseB, a13}` checked by gate-08.
- Test `uat-studio/test/l5-catalog.test.ts`: every screen has no banned strings (old
  parity/old-menu/localhost/placeholder words checked by gate-08); `SCREENS` title is the
  canonical H1 (Home `Grow the Machine — The Part Wall`); every area `wallName` has no trailing
  parenthetical scope descriptor and `${id} — ${wallName}` equals the `area-AXX` title from
  `data/steps.md`; every action block has all 6
  non-empty facts and two folds; 7 Case A actions; A13 6 actions; 18 areas with all typed fields;
  every verifier id exists; every term has 5–12 word short meaning; Home contains all six promises,
  6 everyday-payment paragraphs, 18 outline links and the six exact limits bullets; `/states`
  statusLines/table/wording/moneyDefectRule and `/notes` sections/lines/purpose match the authored
  screens exactly; `glossText` glosses first occurrence once,
  longest match wins for overlapping terms, never glosses inside excluded containers/links, yields
  term nodes outside wall-card anchors; `/states`, `/help`, `/notes`, `/reset` content tests.
- Delete/replace old SPA entry: replace `web/src/main.ts` with new entry (old views unused); update
  `web/build.ts`. Old `catalog/acts*.ts` remain unused for WP-13 deletion.
**Must NOT touch:** product code, `build/**`, verifier strings (use `VERIFIER_SPECS`), server routes
except static entry resolution if needed. No new dependencies (no Vue for UAT; plain DOM; Bun.build
only).
**Gate commands / expected:**
```bash
cd /home/salem/payment-gateway-monolith/uat-studio && bun run build && bun run typecheck && bun test
cd /home/salem/payment-gateway-monolith
bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh   # PASS after WP-03 deploy
bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh # PASS after WP-03 deploy
# Full gate-07 requires WP-13's l5-no-parity.test.ts; gate-08 requires WP-10 Case B catalog;
# gate-09 requires WP-10/11/12. Record these expected red states in tracker.md; do not weaken gates.
```
Unit tests for this slice (`l5-catalog.test.ts` slice assertions, `l5-server`, `l5-datalab`,
`l5-verifiers`) pass.
**Browser steps (owner checkpoint demo on local test server after WP-03 deploy with this build):**
1. `/` at 1440 and 390: H1/lead/Start Case A visible in first screenful, no sideways scroll, all 18
   cards open `/areas/Axx`, clicking `pg-native`/`WAL` chips inside A13 card opens the term panel
   without navigating; every nav/footer/jump-menu link resolves.
2. `/case-a`: by-hand prep → R1/R2/R3; `Check now` case-a-ready passes; API Action 1 → OTP screen
   shows Payment Reference; choose confirm key; confirm returns UNKNOWN; actions 2–7 show real
   verifier results. Switch to Data Lab tab; run `prepare-case-a` → fresh link, ready check passes;
   repeat works. `/states`, `/help`, `/reset`, `/notes` render exact copy.
3. `/areas/A13`: six verifier cards return expected statuses (limits NOT VERIFIED); page
   headers/labels read as in data.
4. `/data-lab`: three actions only; preflight/run/logs; no secret in network responses/logs.
5. `/reset` clears only visit marks; progress line updates to 0 of 42; no product data changes.
**Evidence:** gate outputs, screenshots `/tmp/opencode/uat-wp09-{home,case-a,a13,datalab}.png`
(not committed), owner checkpoint summary in `tracker.md`.
**Stop and ask:** if a live label or response shape conflicts with the authored slice, if a verifier
endpoint 404s, if a credential is missing, or if the owner requests a change at the checkpoint;
write the exact item in `questions.md` and stop this package.
**STOP for owner checkpoint** after this package: do not start WP-10 until the owner reviews the
slice and approves continuing.
