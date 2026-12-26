# Screen 07 — All areas index and area page template

## `/areas` — All areas — the wall index

- H1: `All areas — the wall index`
- Lead: `Every area is open from day one. Pick any outline; each page explains its own words and gives one real first action in the running system. Order is reading order only.`
- Grouped list (links): **On the rail** A02, A04, A05, A12, A17; **Under the floor** A01, A06, A13, A15, A16; **The back office** A03, A07, A08, A09, A10, A11; **The workbench** A14, A18.
- Each item: `Axx — ‹wall name›` with the red tag in one line.
- Bottom links: `Home` → `/`, `Case A` → `/case-a`, `Case B` → `/case-b`.

## `/areas/A01` … `/areas/A18` — exact page template

The builder transcribes each area block in `data/areas.md` verbatim. The page renders, in order:

1. Shared shell (`screens/00-shell-navigation.md`).
2. The area's `wallName` — the text after `AXX — ` in the `data/areas.md` heading with the trailing parenthetical scope descriptor removed; it equals the `area-AXX` `Title (exact)` in `data/steps.md` after the id prefix — as H1 prefixed with its id: for example A13 `Fireproof vault & time machine` → `A13 — Fireproof vault & time machine`; A13 uses `screens/06-a13.md` instead of this template. The parenthetical scope descriptor is editorial only and never rendered in the H1 or `SCREENS`.
3. Exact surface labels, in this order and with these words:
   - `Red tag` followed by the quoted red tag.
   - `What is missing` followed by the missing-part sentence.
   - `Wall picture` followed by the picture sentence.
   - Heading `What this part does and how it connects` followed by the area's surface text.
   - Heading `Your first action in the running machine` followed by the area's six-fact action block with labels **Where**, **Do**, **Enter**, **See**, **Meaning**, **If not**.
   - Read-only verification card for the area verifier listed in `data/steps.md`: button `Check now`; expected lines from `data/verifiers.md`; shared status blocks from `screens/09-states.md`.
   - Two closed folds with exact titles `How it works` and `Proof`, containing the area's fold text.
   - Line labelled `Where the wall strains` with the area's one honest line.
   - Line labelled `Related parts` with the links listed in the area block.
4. `Next` link: send the tester to the next area in reading order unless the current area is A13 (then `Next: A14 — Dials, switches & sync rail`); the primary action for every non-A13 area remains the read-only verification button. Secondary links: `All areas`, `Back to top`.

The only controls on an area page are: navigation links, term chips, copy buttons for example values, the read-only `Check now` button, any labelled text input inside the `[data-verify-card]` for parameters its verifier allows (only A04's `area-a04-pay-summary` allows optional `linkKey`, rendered with the shared `Link key` label; all other area verifiers take no inputs), the two folds, and links to related areas/Home. There are no mutation controls, no “mark as done” controls, no preparation switch buttons and no Data Lab controls inside an area page (Data Lab is reached from its own top-nav link).

## Required verification per area

| Area | Verifier id | Expected summary (full in `data/verifiers.md`) |
|---|---|---|
| A01 | `area-a01-jobs-outbox` | Jobs & Outbox summary HTTP 200 with unpublishedOutbox, auditOutboxQueued, jobs24h, failedNotifications, ledger fields |
| A02 | `area-a02-routes` | 20 routes, `byHealth` counts, at least 1 ACTIVE with `effectiveHealthState` |
| A03 | `area-a03-merchants` | `summary.total > 0`; `Development Test Merchant` ACTIVE with KYB VERIFIED |
| A04 | `area-a04-pay-summary` | pay summary 200; visible rails > 0; LYD |
| A05 | `area-a05-transactions` | transactions list total > 0; summary reports total24h, settled24h, failed24h |
| A06 | `area-a06-journal-entry` | journal entries > 0; newest entry balanced |
| A07 | `area-a07-cashouts` | cash-outs list total > 0; summary reports totalOpen and pendingCount |
| A08 | `area-a08-approvals` | approvals summary `totalPending > 0`; `byState` object and `byDomain` array of `{domain,count}` |
| A09 | `area-a09-aml-queue` | confidential AML cases > 0 |
| A10 | `area-a10-aml-reports` | regulatory reports list/summary total > 0; drafts > 0 |
| A11 | `area-a11-operator-cases` | operator cases summary.total > 0 |
| A12 | `area-a12-fake-rails` | plane SANDBOX; reference ready; 20 rails; 20 scenarios |
| A13 | full page `screens/06-a13.md` | six A13 verifiers |
| A14 | `area-a14-platform-settings` | settings/definitions/flags/workers HTTP 200 |
| A15 | `area-a15-users` | operator user role OPERATOR, 8 authorities, no `aml:*`, no `*` |
| A16 | `area-a16-communication` | communication status 200; status.email enabled/configured true; status.sms.enabled false |
| A17 | `area-a17-portals` | Admin/Merchant/Checkout/Fake Rails portals respond 200 |
| A18 | `area-a18-guide` | Admin portal `/guide` 200; Academy progress endpoint 200; client-side counts reported NOT VERIFIED if unavailable via API |

Area page failure states: use the shared blocks in `screens/09-states.md`. If a verifier returns
`BLOCKED` because a server credential is missing, the page still renders its content; it never
hides the area and never shows a fake pass.
