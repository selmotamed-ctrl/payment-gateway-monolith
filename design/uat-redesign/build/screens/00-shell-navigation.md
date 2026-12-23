# Screen 00 — Shell, navigation, Arabic chrome, shared states

Exact copy below is user-facing English unless placed in the **EN / AR chrome** table. The builder
transcribes it verbatim into `uat-studio/catalog/l5/chrome.ts` and `screens.ts`. No other shell
text is allowed; every shell label, button, state label and fold title has a key in the table
below and is rendered through `t(key)`.

## Persistent chrome (every screen)

- Document `<title>`: `The Part Wall — UAT for the payment gateway`
- Skip link: `Skip to content` (key `skip`)
- Top bar left: `THE PART WALL` (key `brand`)
- Top bar centre (one line, read from the current screen): `You are here: <wall caption>` (key
  `youAreHere` plus the exact `wallCaption` from `data/steps.md`)
- Top bar right links (exact labels/keys): `Home` (`navHome`) · `Case A` (`navCaseA`) · `Case B`
  (`navCaseB`) · `All areas` (`navAllAreas`) · `Data Lab` (`navDataLab`) · `If something goes
  wrong` (`navStates`) · `Help` (`navHelp`) · `Notes and limits` (`navNotes`) · `Reset progress`
  (`navReset`).
- Top bar right utility, after the links: the **Jump to a screen** disclosure
  `<details data-jump-menu>` whose summary is exactly `Jump to a screen` (`jumpToScreen`) and
  whose menu is a list of links, in this order: `Home` → `/`, `Case A` → `/case-a`, `Case B` →
  `/case-b`, `A13` → `/areas/A13`, `All areas` → `/areas`, `Data Lab` → `/data-lab`, `If
  something goes wrong` → `/states`, `Help` → `/help`, `Reset progress` → `/reset`, `Notes and
  limits` → `/notes`, then the seven Case A step titles in order from `data/steps.md`
  (`case-a-step-1`…`case-a-step-7`), then the five Case B step titles in order
  (`case-b-step-0`…`case-b-step-4`). Every menu link navigates and closes the disclosure. Then
  the language button `[data-uat-locale-toggle]` showing `العربية` when the current locale is
  English and `English` when Arabic (key `languageSwitch`; EN value `العربية`, AR value
  `English`). Theme is inherited from the browser (`prefers-color-scheme`), no theme toggle
  required.
- Top bar second line (the wall strip, root hook `[data-uat-wall-strip]`): the three solid rail parts `Shop → Payment Gateway → Bank`
  (`wallRail`), then 18 links labelled `A01` … `A18` in order (`title`/aria-label = area name from
  `data/areas.md`; stable hook `data-wall-link="A01"`...`A18` on these strip links); visited areas get class
  `is-visited` and `data-wall-state="solid"`, unvisited areas get class `is-outline` and
  `data-wall-state="outline"`; the current area gets `aria-current="page"`. The Home wall cards
  use the separate hook `data-wall-area="Axx"` (18 cards only, never duplicated on the top bar).
  On phones the strip collapses behind the labelled button `All areas` (opens the same 18-link list);
  the top bar stays sticky at the top, height ≤ 96 px.
- Bottom-right on every screen after 400 px scroll: a link button `Back to top` (`backToTop`) that
  scrolls to the top and moves focus to the page `H1`.
- Footer links: `Home` · `All areas` · `Data Lab` · `If something goes wrong` · `Reset progress` ·
  `Help` · `Notes and limits`; and the progress line `{visited} of {total} screens visited`
  (`progressVisited`, `total` = 42 from `summary.screens`).
- Unknown route: the shell renders an `<h1>` `Not found` (`notFoundHeading`), body `This address
  does not match a screen.` (`notFoundBody`) and link `Back to Home` → `/` (`notFoundBack`), with
  title unchanged and no console error.

### Shared interactive controls (authored copy and markup)

- **Read-only verification card (`[data-verify-card]`)** — each read-only verification card root
  carries `data-verify-card` and `data-check-id="<checkId>"`. It is never inside a `<form>`. Each
  allowed parameter for that check renders as one labelled `<input type="text" autocomplete="off"
  spellcheck="false">` inside the card, with an explicit visible `<label>` (or `aria-label`) —
  never a placeholder-only name. Shared label text (unless the screen names a more specific one,
  such as `/case-a`'s `Your sbx_ link key`): `Link key`, `Attempt id`, `Reference`, `Case id`.
  The card's action button is `Check now` (label `Checking…` while running). Every Case B card
  that accepts `caseId` also renders a `Use last lookup` button: always present, disabled
  (`disabled` attribute) until a lookup result exists in memory, and when clicked fills that
  card's inputs from the in-memory lookup result without sending a network request. No `<select>`,
  `<textarea>`, password/file/number input, `submit`/`button` input, or radio/checkbox outside
  `[data-prediction]` is allowed in a verification card.
- **Preparation switch** — only `/case-a` and `/case-b` render the preparation switch. It is two
  authored `<button type="button" aria-pressed="true|false">` controls labelled `By hand` and
  `Data Lab (quick)` (`switchByHand` / `switchQuick`); both buttons stay visible while the selected
  branch content is the one visible and `By hand` opens first. Never implement the switch with `<select>` or radio inputs. Action/step
  pages and A13 render no switch buttons (A13 shows only the static `Data Lab (quick) — not
  available` note).

## Screen layout (L5 Part Wall)

1. **Wall band** (dashed outlines turned solid for visited areas; hook `[data-wall-band]`): a
   compact visual rail `Shop → Payment Gateway → Bank` with the current area plaque highlighted
   (`[data-brass-pin]` marks the current place) and a caption `You are here: <wall caption>`. The
   band sits above the `H1`; it is never a card wall.
2. **H1** (screen title; the exact `Title (exact)` from `data/steps.md` for that path — Home is
   `Grow the Machine — The Part Wall`; areas are `Axx — <wallName>` without the scope parenthetical
   from `data/areas.md`) and a one-line plain lead.
3. **What you will prove / Why this matters** (surface, no fold).
4. **Do this** — action blocks (six labelled lines: **Where**, **Do**, **Enter**, **See**,
   **Meaning**, **If not**).
5. **Read-only verification** card (one per verifier group) with button `Check now` (label changes
   to `Checking…` while running); result area shows one of the exact state blocks in
   `screens/09-states.md`.
6. **Folds** (closed `<details>`): `How it works` and `Proof`. A fold never contains a required
   step, required value or needed link; the surface repeats any prerequisite before the action.
7. **Next** link (exactly one primary next action per screen; `nextPath` from `data/steps.md`) and
   a secondary `Back` link.

Terms: on each screen, the first occurrence of any term in `data/terms.md` is rendered as
`word (short meaning)` automatically; every later occurrence is a dotted chip that opens the
definition panel. The panel shows the term, the short meaning, the full meaning, a closed
`For developers` sub-line containing the Rust reference, and a `Close` button. Escape and the
backdrop close it and return focus to the term. Clicking a term inside a link **does not** navigate
(preventDefault + stopPropagation).

### Deterministic term-gloss rule (`GLOSS_TEXT`)

- `GLOSS_TEXT(text, seen)` scans plain text in DOM order; `seen` is a fresh `Set<string>` per
  screen and is updated when a term is rendered.
- Match against every `TERMS[].term` **longest first** by character length (ties alphabetical),
  case-insensitively for ASCII letters, at a word boundary (an ASCII letter/digit before/after the
  match forbids the match). Multiword, slash, colon, asterisk and `sandbox:` terms match as the
  exact phrase text (for example `Dispute / chargeback`, `STR / LTR`, `Wildcard authority *`,
  `sandbox:write`).
- Only text nodes in non-anchor prose/content containers are scanned: never `<a>`, `<button>`,
  `<code>`, `<pre>`, `<script>`, `<style>`, attributes, link labels or fold `<summary>` text.
  Wall-card titles are plain anchors; wall-card descriptions are sibling text scanned normally,
  so term chips are never inside an anchor.
- The first match of a term on a screen yields `{type:"term", term, glossed:true}` and the
  renderer prints `word (short)` inline; later matches yield `{type:"term", term, glossed:false}`
  as dotted `[data-term]` chips. If two terms overlap, the longest match at the earliest offset
  wins.
- Terms inside a visible screen's fold body are scanned when the fold body renders; closed fold
  content is not scanned until opened. `seen` never resets while on the same screen.

## Exact labels used by shared controls (EN / AR chrome keys)

| Key | Control | EN (exact) | AR chrome (exact) |
|---|---|---|---|
| `brand` | Brand | `THE PART WALL` | `THE PART WALL` |
| `skip` | Skip | `Skip to content` | `تخطَّ إلى المحتوى` |
| `youAreHere` | Top strip current | `You are here:` | `أنت هنا:` |
| `wallRail` | Wall rail | `Shop → Payment Gateway → Bank` | `المتجر ← بوابة الدفع ← المصرف` |
| `navHome` | Nav Home | `Home` | `الرئيسية` |
| `navCaseA` | Nav Case A | `Case A` | `الحالة أ` |
| `navCaseB` | Nav Case B | `Case B` | `الحالة ب` |
| `navAllAreas` | Nav All areas | `All areas` | `كل المجالات` |
| `navDataLab` | Nav Data Lab | `Data Lab` | `مختبر البيانات` |
| `navStates` | Nav States | `If something goes wrong` | `إذا حدث خطأ` |
| `navHelp` | Nav Help | `Help` | `مساعدة` |
| `navNotes` | Nav Notes | `Notes and limits` | `ملاحظات وحدود` |
| `navReset` | Nav Reset | `Reset progress` | `إعادة ضبط التقدم` |
| `backToTop` | Back to top | `Back to top` | `العودة إلى الأعلى` |
| `languageSwitch` | Language switch | `العربية` | `English` |
| `foldHowItWorks` | Fold 1 | `How it works` | `كيف يعمل` |
| `foldProof` | Fold 2 | `Proof` | `الدليل` |
| `switchByHand` | By hand switch | `By hand` | `يدويًا` |
| `switchQuick` | Quick switch | `Data Lab (quick)` | `مختبر البيانات (سريع)` |
| `readyHeading` | Ready heading | `You are ready when` | `أنت جاهز عندما` |
| `checkNow` | Verify button | `Check now` | `تحقق الآن` |
| `checking` | Verifying | `Checking…` | `جارٍ التحقق…` |
| `statusPassed` | Passed | `Passed` | `ناجح` |
| `statusFailed` | Failed | `Failed` | `فشل` |
| `statusBlocked` | Blocked | `Blocked` | `محجوب` |
| `statusNotVerified` | Not verified | `NOT VERIFIED` | `غير مُتحقَّق` |
| `next` | Next | `Next` | `التالي` |
| `back` | Back | `Back` | `السابق` |
| `copy` | Copy | `Copy` | `نسخ` |
| `copied` | Copied | `Copied` | `تم النسخ` |
| `close` | Close | `Close` | `إغلاق` |
| `cancel` | Cancel | `Cancel` | `إلغاء` |
| `reset` | Reset | `Reset` | `إعادة ضبط` |
| `resetProgressTitle` | Reset progress title | `Reset progress` | `إعادة ضبط التقدم` |
| `resetProgressBody` | Reset progress body | `This clears only which screens you have visited. It does not change any product data.` | `يمسح هذا فقط الشاشات التي زرتها. ولا يغيّر أي بيانات في المنتج.` |
| `resetProgressConfirm` | Reset progress confirm | `Reset my progress` | `إعادة ضبط تقدمي` |
| `predictionLabel` | Prediction label | `Prediction only; nothing is recorded as a product result.` | `توقع فقط؛ لا يُسجَّل شيء كنتيجة للمنتج.` |
| `showAnswer` | Show answer | `Show answer` | `أظهر الإجابة` |
| `dataLabBanner` | Data Lab banner | `Preparation only — Data Lab never performs the behaviour under test.` | `تحضير فقط — لا ينفذ مختبر البيانات السلوك محل الاختبار.` |
| `notWorking` | Not working | `Not available` | `غير متاح` |
| `jumpToScreen` | Jump menu label | `Jump to a screen` | `انتقل إلى شاشة` |
| `progressHeading` | Progress heading | `Progress` | `التقدم` |
| `progressVisited` | Progress count template | `{visited} of {total} screens visited` | `{visited} من {total} شاشة تمت زيارتها` |
| `progressResetSuccess` | Progress reset success line | `Progress reset. Only visit marks were cleared.` | `تمت إعادة ضبط التقدم. مسح علامات الزيارة فقط.` |
| `notFoundHeading` | Not-found heading | `Not found` | `غير موجود` |
| `notFoundBody` | Not-found body | `This address does not match a screen.` | `هذا العنوان لا يطابق أي شاشة.` |
| `notFoundBack` | Not-found link | `Back to Home` | `العودة إلى الرئيسية` |

Arabic scope (owner decision): all body copy is English only; only the chrome labels above,
navigation, buttons, state labels and the shell are bilingual. When locale is `ar`, `<html
lang="ar" dir="rtl">` and Latin body blocks carry `dir="ltr"`; when English, `<html lang="en"
dir="ltr">`. The choice is stored in `localStorage` key `uat.locale` (`en` default).

## Shared status blocks (exact wording; same on every screen)

- **Loading:** `Checking the real server state…`
- **PASSED:** `Passed. The server read the real state and every expected fact matched.`
- **FAILED:** `Failed. The server read the real state and one or more expected facts did not match. Read the observed lines below, fix the cause, then press Check now again.`
- **BLOCKED:** `Blocked. The check could not run. Read the reason and fix, then press Check now again.`
- **NOT_VERIFIED:** `NOT VERIFIED. This cannot be checked from this seat on this test server. It is not a pass.`
- Always render `Checked at <UTC time>` and the observed/expected lists returned by the verifier.
  Never render a client-generated pass mark and never cache a result across reloads.
