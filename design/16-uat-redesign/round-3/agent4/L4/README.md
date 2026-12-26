# L4 — "What happened here?" — Torn Slip — Phase 2 prototype

## Problems first (weak, uncertain, unverified)

1. **Home Reading Key is still long (108 terms).** Every entry is a term actually used on Home and all chips work, but trimming from the script's 55 rows while adding the Gate 1 missing terms (screening, velocity limits, slot, Finalizing, journal lines, chaos presets, formats, KMS, Sandbox Live Mirror, escrow, step log/wire log, session audience, maker-checker, wildcard, MFA, scratch, manifest, pgos1/pgos2, plane ACL, audit) plus the whole-system vocabulary left it heavy. It renders in three columns at 1440 px and one column at 390 px; a further split or shortening is the first thing Review 2 should judge.
2. **No live verification is built.** Per Phase 2 rules this prototype makes **zero network calls**: no fake pass, no simulate buttons, no Data Lab Run controls. Where Phase 4 read-only checks will appear, the step says what the tester should look for in the real app. The "You are ready" checks are described, not executed.
3. **Data Lab is honestly absent.** Case A and Case B show the exact planned Phase 4 action names/behaviour and why all 27 old live actions fail; A13 states there is no A13 Data Lab action (by hand only). By hand opens first in all three switches.
4. **Some exact UI strings are not in the truth pack and are hedged.** The checklist item text in the Seed demo workspace / Approve confirmation dialogs, some Admin runs/object-storage field labels, and menu wording in A13 are given as "tick every required item / look for" with a record-the-UI-gap fallback. Full browser click-through of every Admin route was NOT VERIFIED in Phase 0.
5. **Known product defects remain in the real app** and are described on `#states` with causes and Phase 4 fixes: AML case detail HTTP 500 (`ref_type` cast), search by case reference returns 0, `initiate` response status says `SUCCEEDED` while attempt is `AWAITING_CUSTOMER`, return redirect goes to dead `localhost:5103`, Fake Rails `/ready` is not proxied by Nginx, Admin Chaos exposes only 3 of 5 presets, admin attempt inquiry 404s for Sandbox attempts, `uat.operator@pg.dev` is missing after a DB reset, synthetic merchant password needs Forgot-password + Maildev.
6. **Only A13 is a full station puzzle.** The other 17 areas are compact entries in `#evidence` with their strange record, first door, and real links; they are not full walked routes. No station requires creating data it cannot create.
7. **English-only.** The Gate B question on Arabic scope is still the owner's decision; no Arabic text is invented here.
8. **Still untested live:** a fresh reader's do-it test, real login/checks in the browser (passwords are never in this folder), every deep link while signed out, the exact A13 live rows (the 2026-12-22 failed delta may be replaced by a newer run), and accessibility beyond the checks in `checks.txt` (contrast ratios are computed from the main token pairs; no axe run).
9. **Prototype scope:** everything is one file with hash routes; page state for Three Stories is not persisted, and copy buttons only copy text.

## What needs live verification

- Run the do-it test with a fresh reader on `#case-a`, `#case-b`, `#a13` by hand (no Data Lab), and check they never guess a field or button label.
- Confirm the exact dialog/menu labels live: **Seed demo workspace**, its checklist wording, **Approve** / **Run action** checklist, **Verify & Pay**, **Check status now**, **Review** drawer, Fake Rails **Scenarios & chaos**, `/system/backups` runs list and `/system/object-storage` fields.
- Confirm the A13 snapshot or record the newest scheduled delta row honestly; verify `uat.operator@pg.dev` exists; verify Maildev delivery for the merchant reset/sign-in codes.
- Confirm the planned Phase 4 read-only checks and Data Lab actions match the eventual build before Gate B.
- Review 2 should reassess the Home Reading Key length and whether the 18-station tour is readable on a phone.

## How to open

Open **`index.html`** directly in a browser (works offline; no server or network needed for the page). Routes: `#home`, `#case-a`, `#case-b`, `#a13`, `#evidence`, `#states`. Each opens directly, all internal links resolve, and `#states` is a separate page, not a demo toggle on a step.

- Real test-server links are plain outbound links to the URLs in `truth/_testenv.md` (Admin `:8080`, Merchant `:8082`, Checkout `:8083`, Fake Rails `https://:8447`, Maildev `:1080`, edge APIs `:4101–:4104`). They were not clicked automatically during checks; HTTP status was verified with curl (see `checks.txt`).
- No passwords or secrets are stored in any file. Sign-in is by hand with privately handed credentials.

## Evidence in this folder

- `index.html` — self-contained prototype (inline CSS/JS, real forms guidance, working terms/folds/switch/Three Stories/copy-only buttons).
- `checks.txt` — real output from headless Chromium/Playwright: 206 checks, 0 failures; all routes, links, no errors, no sideways scroll at 1440/390 px, screenshots, full button/form/network/event-handler inventories, 4.5 banned-control proof, term chips, folds, switches, copy and Three Stories interactions, content/correction checks, contrast, plus curl reachability and file hash.
- `shots/` — full-page PNGs for `#home`, `#case-a`, `#case-b`, `#states`, `#a13`, `#evidence` at 1440 px and 390 px.
- `verify.mjs` — the exact Playwright verification script used to produce `checks.txt` (run from `tests/` with `node --input-type=module < ../design/16-uat-redesign/round-3/agent4/L4/verify.mjs`).
