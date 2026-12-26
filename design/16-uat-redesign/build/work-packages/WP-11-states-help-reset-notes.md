# WP-11 — Shared controls, copy buttons, mobile polish, link audit and content tests

**Goal:** finish shared interaction polish across every screen (copy buttons, mobile rail/sticky
header, Back to top, term panel, jump menu, link audit) and add the final catalog/content tests.
All pages (`/states`, `/help`, `/reset`, `/notes`, `/case-b/*`) were created in WP-09/WP-10; this
package does not recreate or hide them.

**Requirements / coverage:** R2–R5, R6; C-59, C-63. **Depends on:** WP-09, WP-10.

**Read first:** `screens/00-shell-navigation.md`, `09-states.md`, `10-reset-help-notes.md`,
`data/steps.md`, `data/verifiers.md`.

**Create/Change:**
- `shell.ts` / shared components: finalize the authored `Jump to a screen` `<details>` menu in the
  top bar exactly as specified in `screens/00-shell-navigation.md` (summary `Jump to a screen`, the
  exact ordered links, closes on navigation, keyboard accessible); ensure every internal link in
  shell/Home/Case A/Case B/A3/A13/areas/Data Lab/open pages resolves to a built route; no
  dead links.
- Copy buttons on long example IDs in Case A/A13/Home: label `Copy` → `Copied` for 1.5 s
  (chrome keys `copy`/`copied`); copies only visible non-secret values; never copies a password,
  token, OTP or test token.
- Mobile polish: sticky header height ≤ 96 px at 390 px, `All areas` disclosure collapses the wall
  strip, `Back to top` appears after 400 px scroll and focuses the H1 on activation; test at 390.
- Term panel accessibility: Escape and backdrop close, focus returns to the triggering term;
  clicking a term inside a link never navigates; panel `[data-term-panel]` has `role="dialog"`,
  `aria-modal="false"`, close button with exact label `Close`.
- Verification card: `[data-verify-card]` hook; `Checking…` label while running, exact shared status blocks from
  `STATES_CONTENT.statusLines` (also rendered on `/states`), `Checked at <UTC time>` line,
  observed/expected lists; no client-generated pass marks; results not persisted/cached across
  reloads.
- Tests extend `uat-studio/test/l5-catalog.test.ts` (and catalog/static tests): all nav/footer/jump
  routes implemented; `/states` renders every status label, all four `statusLines`, all table
  wording rows, the full `wording` list and the money-defect stop rule; `/notes` renders
  `NOTES_CONTENT.purpose` and every authored section title and line including every honest limit
  line from Home (`HOME_CONTENT.limits`) and `XLSX_PARSER_UNAVAILABLE`,
  `SERVER_PDF_NOT_CONFIGURED`, `REPORT_SCHEMA_NOT_CONFIRMED`; `/help` contains all required
  topics; no broken internal hrefs (static scan over catalog link map); jump menu has the exact
  list and every target exists; Copy/Copied labels; `/reset` success line exists. (Gate-08 is the
  enforcing exact-copy check for Home limits, `/notes` sections/lines and `/states`
  statusLines/table/wording/rule; these unit tests are supplementary.)
**Must NOT touch:** product code, server, `build/**`, on-screen copy authored in `screens/**`/
`data/**` (do not translate or add prose).
**Gate commands / expected:**
```bash
cd /home/salem/payment-gateway-monolith/uat-studio && bun run build && bun run typecheck && bun test
cd /home/salem/payment-gateway-monolith
bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh  # PASS (catalog complete from WP-09/10)
# gate-07 still waits for WP-13's test/l5-no-parity.test.ts; gate-09 still waits for WP-12 Arabic chrome.
```
**Browser steps:** click every nav/footer/jump-menu link on every screen → no 404; `/states` shows
all blocks; `/reset` clears visit marks only (progress line resets to 0 of 42; no product data
changes); mobile 390 no horizontal scroll; copy button shows `Copied` then restores; term panel
Escape restores focus; Back to top works.
**Evidence:** gate-08 output, link-map report from test.
**Stop and ask:** if any link from `screens/00`/`01`/`03`/`05` has no target route defined in
`data/steps.md`; record the exact missing link in `questions.md` and stop that link.
