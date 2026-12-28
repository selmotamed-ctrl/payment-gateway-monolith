---
id: admin-ui.guide
title: Admin Guide and Academy
status: implemented
confidence: high
last_verified: 2026-12-28
verified_against: admin-detail-pages-remediation-2026-12-28
code:
  - admin-front/scripts/extract-guide-content.ts
  - admin-front/scripts/extract-academy-content.ts
  - scripts/overhaul-guide-and-academy-clarity.ts
  - admin-front/src/content/guide/**
  - admin-front/src/content/guide/ar/**
  - admin-front/src/components/guide/**
  - admin-front/src/pages/guide/**
  - admin-front/src/content/academy/**
  - admin-front/src/components/academy/**
  - admin-front/src/pages/academy/**
  - admin-front/src/constants/i18nAcademy/**
  - admin-front/src/styles/academy/**
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/crates/pg-domain-academy/**
  - backend-rs/content/academy/**
design_sources:
  - design/07-guides-and-academy/guide_system_design_and_content.md
  - design/07-guides-and-academy/academy_system_design_and_content.md
  - design/07-guides-and-academy/academy_content_fixes.md
  - design/07-guides-and-academy/academy_content_questions.md
  - design/07-guides-and-academy/accuracy-audit-2026-11-25.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - tests/unit/guide-content.test.ts
  - tests/unit/guide-search.test.ts
  - tests/unit/guide-screen-resolution.test.ts
  - tests/unit/guide-widgets.test.ts
  - tests/unit/guide-markdown-refs.test.ts
  - tests/unit/academy-content.test.ts
  - tests/unit/academy-lab-scoring.test.ts
  - tests/unit/academy-progress-merge.test.ts
  - tests/unit/academy-next-step.test.ts
  - tests/unit/academy-lesson-body.test.ts
  - tests/e2e/admin/guide-reader.spec.ts
  - tests/e2e/admin/guide-palette.spec.ts
  - tests/e2e/admin/guide-context.spec.ts
  - tests/e2e/admin/guide-safeguard.spec.ts
  - tests/e2e/admin/academy-learning.spec.ts
  - tests/e2e/admin/academy-lab.spec.ts
  - tests/e2e/admin/academy-exam.spec.ts
  - tests/e2e/admin/academy-team.spec.ts
  - tests/e2e/admin/academy-a11y.spec.ts
  - admin-front/src/content/__tests__/content-completeness.test.ts
  - backend-rs/crates/pg-domain-academy/tests/**
gaps:
  - The five Academy Playwright specs (`tests/e2e/admin/academy-*.spec.ts`) need a live stack and a back-office account with a known password and MFA off; their assertions were replayed against a mocked API.
  - Labs are practice and graded in the browser by design; their results are recorded but not independently verified by the server. Only exams are server-graded.
  - Content-versus-code disagreements that need a product decision remain recorded in `design/07-guides-and-academy/*_content_questions.md`.
---

# Admin Guide and Academy

## 1. Purpose and scope

This part owns the two employee learning products in `admin-front`:

- The Admin Interactive Guide at `/guide/**`: 15 books, 148 articles (all 148 with an Arabic overlay), 173 glossary terms, 27 safeguard cards, 36 situations, 75 quick answers, 33 context screens, 140-case catalog, five simulators, reading paths, search palette, contextual help and read tracking.
- The Employee Academy under `/academy/**`: eight tracks, 12 modules (including Evolution `m11`), lessons with practice checks, browser-graded labs, server-graded certification exams, 12-month badges, certificates and a `SECURITY_ADMIN` team view.

It does not own the merchant guide or the checkout help center. The implementation history of guide v1/v2 is in `06-guide-v2.md`.

## 2. Guide content pipeline

The canonical content is `design/07-guides-and-academy/guide_system_design_and_content.md`; Arabic article overlays are one Markdown file per article under `admin-front/src/content/guide/ar/<articleId>.md`.

`admin-front/scripts/extract-guide-content.ts` (`bun run content:guide`) parses only the `<!-- CONTENT:BEGIN --> … <!-- CONTENT:END -->` regions, validates every cross-reference and every Arabic overlay's target/title/body, enforces the design counts, and emits committed JSON into `admin-front/src/content/guide/generated/`:

| Artifact | Count / notes |
| :--- | :--- |
| `books.json` | 15 books (Book 0 Start Here … Book 13 Reference, Book 14 Evolution). |
| `articles.en.json` | 148 articles with headings, plain text, roles, UI status and related ids (including provider identity `b06-18` and updated Gateway/Sandbox/guide content). |
| `articles.ar.json` | 148 Arabic article overlays (title, body, headings, plain text) with per-article fallback. |
| `glossary.en.json` | 173 terms with aliases, Arabic term and related slugs. |
| `cards.en.json` | 27 safeguard cards and 123 required checklist items. |
| `playbook.en.json` | 36 situations with screens, cases and articles. |
| `paths.json` | 8 reading paths (`ALL` plus seven staff roles). |
| `faq.en.json` | 75 quick answers. |
| `data.json` | `ledger-events`, `visible-rails`, `attempt-transitions`. |
| `context-map.json` | 33 screens, 33 = 32 named screens + `General` fallback; see `04-contextual-help.md`. |
| `error-codes.en.json` | 19 codes parsed from `b13-01`. |
| `edge-cases.en.json` | 140 rows parsed from the v4.1 design. |
| `meta.json` | `contentVersion`, deterministic `generatedAt`, counts, source SHA-256 and Arabic overlay count/hash. |

Book 14 is "Evolution: Configuration, Flags & Runtime" (`b14-01` … `b14-10`): configuration registry, feature flags, policies and the regional calendar, workers ops/metrics, sandbox reference sync, API tokens v2, event feed/webhooks/OpenAPI, MT940/camt.053, Ed25519/JWKS and Vault v2/row-level security.

The extractor output is deterministic and byte-stable. The content test re-runs it into a temporary directory and fails on drift, count changes, unresolved links, empty bodies, external URLs, missing context-map routes, missing widgets or a gzip total above the budget. An Arabic overlay for an unknown article id fails extraction; a missing overlay falls back to English.

`scripts/overhaul-guide-and-academy-clarity.ts` is the clarity gate: it labels bare inline `[[a:…]]`/`[[c:…]]`/`[[s:…]]`/`[[g:…]]` tokens outside tables, skips code fences/table rows/already-labelled links and supports `--check` (used by `guide-content.test.ts`). The readers also strip parenthetical reference dumps and render a per-section **Related** tray; the canonical prose keeps the links. The 2026-11-07 overhaul rewrote 101 articles and 40 lessons; later accuracy sweeps corrected facts without changing ids/counts.

## 3. Guide reader and navigation

Eight routes are registered with no authority gate:

| Route name | Path | Page |
| :--- | :--- | :--- |
| `AdminGuide` | `/guide` | Home: start here, role path, continue reading, books, tools, playbook. |
| `AdminGuideBook` | `/guide/book/:bookId` | Ordered article list with per-book progress. |
| `AdminGuideArticle` | `/guide/a/:articleId` | Reader with book outline, TOC, glossary, widgets, report and read toggle. |
| `AdminGuideGlossary` | `/guide/glossary/:slug?` | A–Z glossary and deep-linkable term detail. |
| `AdminGuideTools` | `/guide/tools/:tool?` | Five client-only simulators. |
| `AdminGuidePlaybook` | `/guide/playbook/:id?` | Situation cards and linked cases/articles. |
| `AdminGuideCards` | `/guide/cards/:id?` | Safeguard card catalog. |
| `AdminGuideEdgeCases` | `/guide/edge-cases` | Filterable 140-case catalog. |

`MarkdownView` uses `markdown-it` (`html:false`, `linkify:false`) and adds callouts, diagram fences, table scrolling, stable heading ids, article/card/situation/glossary links, first-occurrence glossary auto-linking and widget placeholders. Markdown and edge-case tables keep a `9.5em` minimum column width so a wide table scrolls inside its focusable wrapper instead of breaking words.

Language behaviour:

- The article page loads `loadGuideArticleSet(isArabic)`; when the locale is Arabic the reader swaps to `articles.ar.json`, switches the document to RTL and re-localizes book titles. Switching language reloads the article and scrolls to the top.
- Each Arabic entry is a full localized overlay rather than a machine translation; a missing overlay would fall back to English with a translation-pending state.
- Authored code identifiers and amounts inside Arabic prose stay LTR and are bidi-isolated; Arabic headings have no letter-spacing.

The clarity renderer adds automatic parenthetical reference extraction (typed pills, `data-ref-kind`/`data-ref-id`), short inline labels (12-word/short-title fallback), `:::summary` ("In plain words") and `:::refs` ("Where to go next") callouts, and a keyboard-accessible reference preview popover (type badge, title, reading time or risk, snippet, **Stay here** / **Read full page →**) in the full reader. Compact views (context help, safeguard dialog, academy help drills) keep direct navigation.

## 4. Search and contextual help

`GuideSearch.ts` builds a lazy MiniSearch index over articles (both languages as loaded), terms, cards, situations, edge cases, quick answers and error codes. Index and queries lowercase text, strip Arabic diacritics/tatweel, unify alef/ya/ta-marbuta and convert Arabic-Indic digits. Searches use prefix matching, fuzzy 0.2 and `AND` with an `OR` fallback; results are grouped with at most eight per type.

`GuideSearchPalette` is mounted in the default layout. `Ctrl/Cmd+Shift+K` opens the guide palette on every admin route; `Ctrl/Cmd+K` opens the global record palette (which also searches guide entries). The app-bar trigger and drawer "Search guide…" button open the guide palette. Recent documents are stored under `pg.guide.recent`.

`PageHeader` renders `ContextHelpButton`; the shared `ContextHelpDrawer` resolves the route through `resolveGuideScreenForPath` and shows the screen summary, safeguard cards, situations and articles. `SafeguardDialog` is mounted globally and `useSafeguard(cardId).confirm()` blocks 26 wired risky actions until every required box is ticked; Cancel resolves `false` without sending a request. See `04-contextual-help.md`.

## 5. Simulators

Five deterministic client-only tools live in `components/guide/widgets/`:

- `TransformSandbox` — closed operation library with `decimal.js` rounding.
- `CryptoLab` — HMAC-SHA256 with the exact canonical string, key byte length and output encoding.
- `LedgerExplorer` — the journal events with a tokenizer/`Decimal` expression engine (no `eval`).
- `VisibleRailsExplainer` — the nine predicates and route-level checks.
- `AttemptStateExplorer` — the teaching transition table, including `SAME` events and `UNKNOWN`.

Each has Reset, an explanation panel, bilingual labels and a "teaching tool, not the real system" statement. Unit tests cover the published vectors.

## 6. Progress record

One JSON record per user in `users.academy_progress_json` (the column pre-dates the rebuild; no migration). It is shared by the Guide and the Academy.

```ts
AcademyProgress { schema:1; rev; startedAt; updatedAt; contentVersion; activeTrack?; integrityAcceptedAt?;
  guideRead: Record<articleId,{v,at}>; lessons: Record<lessonId,{at,v,checkScore:0|1|2}>;
  labs: Record<labId,{bestScore,attempts,passedAt?,criticalErrors,v}>;
  exams: Record<examId,{attempts[],open?,passedAt?,v}>; badges: {id,track,earnedAt,expiresAt,v}[] }
```

- **Browser-writable keys** are only `guideRead`, `lessons`, `labs` and `activeTrack`, through `PUT /api/v1/admin/academy/progress` with `{ baseRev, patch }`. The server ignores `exams`, `badges`, `contentVersion`, `rev`, `schema`, `integrityAcceptedAt` and `_server` in a patch, and drops unknown lesson/lab ids.
- **Server-written keys** are `exams`, `badges`, `integrityAcceptedAt`, `rev`, `contentVersion`.
- **Merge rules** agree between `pg-domain-academy` and `components/academy/progressMerge.ts`: lessons keep the later `at`; labs keep the max `bestScore`/`attempts`, the earliest `passedAt` and the best entry's `criticalErrors`/`v`; `guideRead` keeps the later `at`. Keys are never deleted: un-reading writes a tombstone `{ v: "", at }`.
- **Concurrency:** a stale `baseRev` returns `409 ACADEMY_REV_CONFLICT` with `details:{progress,rev}`; the client refetches, merges and retries once. `rev` also bumps on exam start/submit. The store compare-and-swaps on the user row (retry, then `ACADEMY_BUSY`).
- **Server-only state** lives under the reserved `_server` key (open exam sessions, previous attempt question ids, counters, submitted session ids). `publicProgress()` strips it, including from `/users/:id`. The stored record is size-limited (`413 ACADEMY_PROGRESS_TOO_LARGE`).
- **Legacy rows** without `schema:1` are replaced by a fresh record carrying over only `guideRead`.
- **Client:** `useAcademyProgress` keeps the last record and unsent patches in `localStorage["pg.academy.progress"]`, stamped with the owner user id; another user's record or queued patches are dropped, never adopted. A failed save never blocks learning and shows a "not saved yet" indicator. `useGuideProgress` is a thin layer over it and migrates `pg.guide.read` once.

## 7. Academy

### 7.1 Content pipeline

`admin-front/scripts/extract-academy-content.ts` parses only the `<!-- CONTENT:BEGIN --> … <!-- CONTENT:END -->` whole-line markers, validates every block/reference, deep-validates lab JSON and writes deterministic output:

| Output | Content | Audience |
| :--- | :--- | :--- |
| `admin-front/src/content/academy/generated/` | `meta`, `tracks`, `modules`, `lessons.en` (markdown body, rendered html, plain text), `checks.en` (with keys), `labs.en` (with keys), `drills.en`, `pages.en`, `lab-vectors`, `exam-blueprints.public` (no question ids) | browser |
| `backend-rs/content/academy/exam-bank.json` | 242 exam-pool questions with keys + 8 blueprints | server only, never served |
| `backend-rs/content/academy/catalog.json` | tracks → lesson/lab/exam ids, titles and badge ids; no questions | server (eligibility, team view) |

Counts (asserted by `academy-content.test.ts`): **8 tracks, 12 modules, 58 lessons, 116 lesson checks, 242 exam-pool questions (227 single, 13 number, 2 order; 49 critical), 18 labs / 104 tasks, 8 exams, 13 drills, 7 pages** (+ `lab-vectors`). Generated output is ~75 KB gzipped (budget 600 KB). Exam-pool question ids never appear under `admin-front/src/content/academy/generated/`.

### 7.2 Tracks, badges, routes

`FOUNDATION` (everyone) plus one role track per back-office role (`OPERATOR`, `SUPPORT`, `FINANCE`, `COMPLIANCE`, `MLRO`, `GATEWAY_ADMIN`, `SECURITY_ADMIN`). Required tracks = Foundation + role track. Badges last 12 months and show **Recertification required** when expired or when `meta.recertifyFrom` is newer than the badge version. Certification is evidence, not permission: nothing switches authorities on a badge.

The Evolution module `m11` ("Evolution: Configuration, Flags & Runtime Operations", 285 minutes) has seven lessons (`l-m11-1` … `l-m11-7`), two labs (`lab-evolution-config`, `lab-evolution-ops`) and two drills (`drill-evolution-flag-rollout`, `drill-evolution-worker-pause`) plus exam items; it is part of the Security/Gateway learning path.

| Route name | Path | Notes |
| :--- | :--- | :--- |
| `AdminAcademy` | `/academy` | My learning: active track, Continue, rings, badges, Guide reading. |
| `AdminAcademyTracks` / `AdminAcademyTrack` | `/academy/tracks`, `/academy/track/:trackId` | Modules, lesson/lab state, exam Locked (missing prerequisites in words) / Ready. |
| `AdminAcademyModule` / `AdminAcademyLesson` | `/academy/module/:moduleId`, `/academy/lesson/:lessonId` | Lesson body, Read now list, two checks, **Mark lesson complete**. |
| `AdminAcademyLab` | `/academy/lab/:labId` | Lab runner. |
| `AdminAcademyExam` | `/academy/exam/:examId` | Briefing → runner → result. |
| `AdminAcademyCertificate` | `/academy/certificate/:badgeId` | Printable certificate and status/actions aside. |
| `AdminAcademyTeam` | `/academy/team` | `SECURITY_ADMIN` only (router role, admin-edge, core). |
| `AdminAcademyHelp` | `/academy/help` | Learner texts, trainer guide, optional live drills (staging only). |

All ten route names are in the guide context map's `Academy` screen. No route has an authority gate except Team.

### 7.3 Labs (browser)

`components/academy/labScoring.ts` is pure and unit-tested against the published vectors. Six task kinds: choice, multi, ledger, order, checklist, numeric. Rules: a hint costs 1 point (floor 0); multi `max(0,(right-wrong)/totalCorrect)`; ledger compares Decimal cells per expected line and penalises non-zero cells on unexpected accounts (live Balanced/NOT BALANCED badge); order partial credit rounds down to one decimal; any critical option or wrong id is a critical error. Lab score = round(100·earned/possible); pass = ≥ `passPercent` (80) with zero critical errors. Labs are deterministic, make no network calls except saving progress, and show a TRAINING ribbon and a `SANDBOX` badge. `progress.labs` keeps best score, attempts, first pass and the critical-error count of the best attempt.

### 7.4 Exams (server)

Endpoints under `/api/v1/admin/academy/` (admin-edge proxy → core): `GET progress`, `PUT progress`, `GET exams/:examId/eligibility`, `POST exams/:examId/start`, `POST exams/:examId/submit`, `GET team`, `GET team/export`, `GET certificates/:trackId/verification`, `POST certificates/:identifier/revoke`. admin-edge rate-limits (60 requests/minute per user, `429 ACADEMY_RATE_LIMITED`). Merchant principals get `403 ACADEMY_BACK_OFFICE_ONLY`.

- **Eligibility:** role exams need a valid Foundation badge, every lesson completed, every lab passed (`bestScore ≥ passPercent` and `criticalErrors == 0`, else `lab_critical`), and the cooldown after a failed attempt. After three consecutive failures each module below 70 % in the last attempt needs a lesson re-opened after that attempt. `missing[].text` names lessons/labs by title.
- **Start** requires `{ integrityAccepted: true }` and the three briefing checklist keys, records `integrityAcceptedAt`, and returns a live session again (`resumed:true`) with the same questions and option ids. The set is built deterministically from `sha256(userId:examId:attemptNumber)` → mulberry32, prefers questions not in the previous attempt, floors `criticalPick` critical questions, shuffles order and assigns opaque option ids. The start payload has no `correct`, `critical`, explanation, notes or refs.
- **Submit** grades one point per question (single/true-false exact, multi all-or-nothing, order exact, number `Decimal` within tolerance, unanswered wrong). `scorePercent` rounds half up; pass = `scorePercent ≥ passPercent` and `criticalMissed == 0`. One submission per session (`422 ACADEMY_SESSION_USED`); a submit after expiry + 2 minutes is a failed attempt scored 0 (`expired:true`). A pass issues the track badge (`expiresAt` = +12 calendar months, replacing an older badge). Result items carry the answer, correct answer, `why`, option notes, refs and the critical flag.
- **Audit:** `ACADEMY_PROGRESS`, `ACADEMY_EXAM_STARTED` (with checklist), `ACADEMY_EXAM_SUBMITTED` (score/pass/critical/attempt only), `ACADEMY_BADGE_ISSUED`, `ACADEMY_TEAM_VIEWED`, `ACADEMY_TEAM_EXPORTED`, certificate link/revoke events. Answers and question ids are never logged.
- **Error codes:** 403 `ACADEMY_TEAM_FORBIDDEN`/`ACADEMY_BACK_OFFICE_ONLY`, 404 `ACADEMY_EXAM_NOT_FOUND`, 409 `ACADEMY_REV_CONFLICT`/`ACADEMY_BUSY`, 413 `ACADEMY_PROGRESS_TOO_LARGE`, 422 `ACADEMY_NOT_ELIGIBLE`/`ACADEMY_INTEGRITY_REQUIRED`/`ACADEMY_SESSION_EXPIRED`/`ACADEMY_SESSION_USED`.

### 7.5 Team view

`GET team` (role `SECURITY_ADMIN`, audited) returns one row per back-office user (merchant id null, status not `DISABLED`): name, role, maker/checker flags, required tracks, lessons/labs done vs required, badges with expiry, last activity and a status with precedence `RECERTIFICATION_REQUIRED` > `EXPIRING_SOON` (within 30 days) > `CERTIFIED` > `EXAM_READY` > `IN_PROGRESS` > `NOT_STARTED`. No question text, answers or per-question results. The page filters by role/status/search and exports via the server XLSX endpoint; the in-table CSV remains client-side and formula-injection guarded.

### 7.6 Certificates

Each passed track issues a durable `academy_certificates` row with an opaque `publicId`, a short `displayId`, unique per user/track/earnedAt. `GET /academy/certificates/:trackId/verification` returns the issuance ids; the public URL is built from `academyCertificateVerifyUrl` and rendered by checkout-front `/verify/certificate/:publicId` (checkout-edge → core). Verification returns `valid`, `expired` or `revoked` plus holder/track/badge/dates and content version; it never returns email, role or employment status. A new badge supersedes the previous issuance; `SECURITY_ADMIN` can revoke by `publicId` or `displayId` from Team progress. Disabled/deleted users do not expose a valid credential. No HMAC token or user UUID appears in the URL.

## 8. Contracts and invariants

1. The design file content is the single source of truth; prose is never retyped into TSX.
2. Generated JSON is committed and byte-stable; a count change updates the design table and meta counts.
3. Guide content contains no live data, external links or secrets.
4. Guide routes have no authority gate; every admin may read the guide.
5. Money math in simulators uses `decimal.js`; no `eval`, `new Function` or `vm`.
6. Safeguards never replace existing confirmations or maker-checker rules.
7. Opening contextual help must not reset the current form.
8. The guide and Academy share one progress record; a save from either preserves the other's fields.
9. Exam keys, `critical` flags and explanations never reach the browser before submit; the browser cannot write `exams` or `badges`.
10. The Academy never changes `is_maker`, `is_checker`, a role or an authority.
11. The Academy composes shared `@pg/ui` primitives and `src/styles/academy/*.css`; no parallel button/chip/card kit, no page-width cap (only `.ac-prose` has a measure) and `PageHeader` literally present in every academy page entry.
12. Strings with `{placeholders}` are translated with their values (`t("Continue: lesson {title}", { title })`); authored English interpolated into a translated sentence is wrapped with `isolate()`.
13. Arabic overlays live beside the English content (`src/content/guide/ar/<id>.md`); an overlay for an unknown id fails extraction, and a missing overlay falls back to English. The repository set is complete today (148/148) and `meta.translations.ar` records the count/hash.

## 9. Verification

```bash
cd admin-front && bun run content:guide && bun run content:academy && bun run type-check && bun run test:unit && bun run build
bun scripts/overhaul-guide-and-academy-clarity.ts --check
cd tests && bunx vitest run unit/guide- unit/academy-
cd backend-rs && cargo test -p pg-domain-academy
cd tests && bunx playwright test --project=admin e2e/admin/guide-*.spec.ts e2e/admin/academy-*.spec.ts   # needs a deployed stack
```

## 10. Authoring standard

Every new or edited Guide article and Academy lesson follows this standard: readers range from an intern to the CEO and most read English as a second language, so articles are layered.

**Article anatomy.** (1) `:::summary Big picture in 20 seconds` — at most two sentences, 45 words. (2) An opening in everyday terms, with at most one analogy and where it stops being true. (3) Short `###` sections whose headings say what they answer. (4) A worked example with the shared cast wherever numbers or a sequence matter. (5) Reference tables only for lookup, at most five columns, no explanations hidden in cells. (6) Operator articles end with what you do and never do. (7) At most three callouts and an optional `:::refs` of at most three links, each with a reason to click.

**Sentences.** Average at most 18 words, none over 28; one idea per sentence; four sentences per paragraph at most; active voice. Introduce a term in its own short sentence before using it; at most one parenthesis per paragraph. One name per concept; no idioms, no "simply/just/obviously". Code identifiers stay exact in backticks but are explained in words first. LYD amounts use three decimals (25.500 LYD) and every example sum is recomputed.

**Links.** Inline links use a natural two-to-six word anchor that reads as part of the sentence; never a parenthetical link or an article id in prose. Inside a table use a bare `[[a:id]]`. Every existing link target is kept.

**Shared cast.** Layla (payer), Noon Mart (merchant), Sadad/MobiCash/Edfali (partner wallets), Ali (operator), Huda (finance), Omar (compliance). Default example: Layla pays 25.500 LYD for a phone case at Noon Mart with Sadad. Example roles follow the approval matrix.

**Facts are sacred.** Rewriting changes readability only. Never add, drop, soften or strengthen a claim, state name, number, limit, role, screen name or safeguard. A claim the code contradicts is corrected only with evidence recorded in `*_content_fixes.md`; a product decision goes to `*_content_questions.md`.

**Lessons.** Six headings in order (`You will be able to`, `Key ideas`, `A worked example`, `Common mistakes`, `Read now`, `Check yourself`); 350–600 words that a learner can pass without opening the Guide; every correct answer and the reason each wrong option is wrong is taught in the lesson; check ids and Read-now links unchanged.

**Review before merging.** A mechanical diff is not enough: the 2026-11-07 rewrite found 21 high-severity and about 67 medium problems only when a second reader compared old text, new text and the code.

## 11. Change history

- 2026-12-02 — Historical counts and scope (superseded 2026-12-17): 15 books / 147 articles with 147 Arabic overlays, 166 terms, 27 cards (123 checks), 36 situations, 73 quick answers, 33 context screens; Academy 8/12/58/116/242/18/104/8/13; Evolution Book 14 and module m11; localized reader; 26 safeguard integrations.
- 2026-11-25 — Two full accuracy sweeps (also recorded in `TRACKER.md`).
- 2026-11-23 — Opaque certificates, lab drafts and exam briefing checklists.
- 2026-11-07 — Clarity overhaul and 101-article/40-lesson rewrite.
- 2026-11-04 — Academy rebuild and Guide v1.

- 2026-12-17: Provider redesign content update — Guide 15 books / 148 articles (148 Arabic overlays), 173 terms, 27 cards (123 checks), 36 situations, 75 quick answers, 33 context screens; new provider-identity article `b06-18` and updated `b01-08`/`b03-03`/`b03-10`/`b03-11`/`b05-01`/`b05-07`/`b06-01`/`b06-10`/`b06-13`/`b07-05`/`b12-01`/`b12-03`/`b12-06`/`b13-05`/`b14-05`/`b14-06` + Arabic overlays; Academy 12 modules / 58 lessons / 116 checks / 242 exam-pool questions / 18 labs / 104 tasks / 8 exams / 13 drills / 7 pages with updated exam bank/lessons; Companion bundle regenerated; extractor/content tests updated.
- 2026-12-17 (audit closure): Guide/Academy/Companion content re-aligned with the final implementation (20-family Sandbox provider seed with Vault-sealed credentials, dedicated Fake Rails PostgreSQL store, manifest runtime contracts, semantic sandbox sync excluding immutable gateways, per-plane object-vault/backup isolation schema 52, strict verification, `BLOCKED_EXTERNAL` external certification and remaining residuals); `content:guide`, `content:academy`, clarity check and Companion content tests pass; provider docs remain English (OD-11) with Arabic portal chrome/learning overlays.


The 2026-12-28 guide revision covers payment reference and key lookup, independent provider diagnostics, application profiles, wallet tabs and routed journal entries. English and Arabic instructions are bundled into the offline companion. Payment link, attempt and webhook routes share the Transactions help screen.

## 2026-12-28 — Detail routes in the Guide context map

The context map now maps the new Live and Sandbox detail routes: `DisputeDetail`/`SandboxMirrorDisputeDetail`, `AdjustmentDetail`/`SandboxMirrorAdjustmentDetail`, `CashoutDetail`/`SandboxMirrorCashoutDetail` and `GlAccountDetail`/`SandboxMirrorGlAccountDetail` (in addition to the existing application/link/attempt/webhook/wallet/journal detail mappings). The guide corpus counts are unchanged (15 books, 148 articles, 173 terms); `content:guide` and Companion `content:sync` were rerun.
