# WP-12 — Arabic chrome, RTL layout, locale switching

**Goal:** implement the owner-approved bilingual chrome (English + Arabic) while keeping tutorial
body English-only; RTL layout for chrome/nav/buttons; locale persistence. All Arabic chrome strings
are already authored in `screens/00-shell-navigation.md` and transcribed into `chrome.ts` in WP-09;
this package wires the runtime locale, RTL layout and tests.

**Requirements / coverage:** R5, I8; owner Gate A Arabic scope decision; C-64. **Depends on:**
WP-09, WP-10, WP-11.

**Read first:** `screens/00-shell-navigation.md` (EN/AR chrome table and scope paragraph);
`build/plan.md` § “Arabic scope”; `screens/10-reset-help-notes.md` reset copy;
`uat-studio/catalog/l5/chrome.ts`.

**Create/Change:**
- `uat-studio/catalog/l5/chrome.ts` — verify every key from the `screens/00-shell-navigation.md`
  table exists in both `CHROME_EN` and `CHROME_AR` with the exact authored values (including
  `brand` AR `THE PART WALL` and `languageSwitch` AR `English`; those two are the only values
  intentionally without Arabic characters). No Arabic for body text; body strings remain English.
- `uat-studio/web/src/i18n.ts` — `getLocale(): "en"|"ar"` from `localStorage` key `uat.locale`
  default `en`; `setLocale(l)`: stores and reloads; `t(key)` returns `CHROME_AR[key]` when `ar`
  else `CHROME_EN[key]`; `applyDocumentLocale()` sets `<html lang>` and `dir` (`rtl` for ar,
  `ltr` for en); on `ar`, body content containers get `dir="ltr"` while chrome/nav stay `rtl`.
- `shell.ts` language button uses `t("languageSwitch")` (shows `العربية` in EN, `English` in AR)
  and carries `[data-uat-locale-toggle]`; all chrome labels (nav, buttons, state badges, fold
  titles, switches, ready heading, Copy/Copied, Close, Back/Next, Reset, progress line, jump menu,
  not-found block) come from `t()`; body content never translated. When Arabic, layout uses logical
  CSS properties (`margin-inline`, `padding-inline`, `inset-inline-start/end`) so the top bar,
  mobile rail, back-to-top, term panel, wall cards and code blocks mirror cleanly without sideways
  scroll.
- Locale switch: clicking the language button calls `setLocale(other)`; `<html lang="ar"
  dir="rtl">`; reload preserves locale; clicking again returns to `en`/`ltr`; body content
  containers (`main`) keep `dir="ltr"` in Arabic mode.
- Tests `uat-studio/test/l5-i18n.test.ts`: every `CHROME_EN` key has a non-empty `CHROME_AR` key
  and vice versa; exact spot strings (Home/الرئيسية, Data Lab/مختبر البيانات, Copy/نسخ,
  Close/إغلاق, Reset/إعادة ضبط, Passed/ناجح, Failed/فشل, Blocked/محجوب, NOT VERIFIED/غير مُتحقَّق,
  How it works/كيف يعمل, Proof/الدليل, By hand/يدويًا, Data Lab (quick)/مختبر البيانات (سريع),
  Progress/التقدم, `{visited} of {total} screens visited` / `{visited} من {total} شاشة تمت زيارتها`,
  languageSwitch EN `العربية` / AR `English`); body copy arrays are English-only (no Arabic
  characters in non-chrome catalog strings except the quoted product subject name
  `زينب الغرياني...` and provider names/data); `applyDocumentLocale` sets dir/lang; `t()` returns
  exact values.
**Must NOT touch:** tutorial prose/body text (no translation), product code, deploy, `build/**`.
**Gate commands / expected:**
```bash
cd /home/salem/payment-gateway-monolith/uat-studio && bun run build && bun run typecheck && bun test
cd /home/salem/payment-gateway-monolith
# Rebuild is done above; redeploy the UAT bundle to the local test server in update mode before gate-09:
./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose
bash design/16-uat-redesign/build/gates/gate-09-browser.sh   # PASS after WP-12 (includes AR chrome/RTL + mobile)
bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh
```
**Browser steps:** click language button → `<html lang="ar" dir="rtl">`, nav/buttons Arabic and
mirrored, body English LTR readable, no horizontal scroll at 390/1440; reload keeps Arabic; back
to English restores; visit a screen, progress count increments, `/reset` clears count to 0 and
shows the authored Arabic success line after switching language; Arabic mode shows Arabic on
`/help`, `/notes`, `/states` and case headings' chrome labels. **Evidence:** gate-09 output,
screenshots `/tmp/opencode/uat-ar-*.png`.
**Stop and ask:** if an Arabic label in the table conflicts with another existing catalogue
(record both and ask; do not silently change one).
