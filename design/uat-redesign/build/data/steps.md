# Steps and action blocks — canonical index

Exact user-facing text lives in `screens/**`; this file is the machine index the catalog must
export (`uat-studio/catalog/l5/steps.ts`, re-exported from `catalog/l5/index.ts`). Every action
block has the six keys `where`, `do`, `enter`, `see`, `meaning`, `ifNot`; every `ScreenAction`
carries them. No action may exist only in a fold. Route paths are real SPA paths (History API) and
hash-free direct links must work on reload.

**Single canonical title / wallName rule:** the `Title (exact)` cell below is the one canonical
page `H1` and `ScreenMeta.title` for every route. The document `<title>` remains
`The Part Wall — UAT for the payment gateway` (shell chrome, not `ScreenMeta.title`). Home's
canonical `title`/H1 is `Grow the Machine — The Part Wall` (also authored in `screens/01`). For
every `area-AXX` row, `title` is exactly `AXX — <wallName>` and `wallName` is the part after
`AXX — ` in this table (for example `Engine block & status board`). The heading text in
`data/areas.md` appends an editorial parenthetical scope descriptor (`## A01 — Engine block &
status board (platform runtime, boot & deployment topology)`); that parenthetical is never part
of `wallName`, `title`, `SCREENS`, or the rendered H1.

## Global routes, wall captions and Next targets

`ScreenMeta` in `uat-studio/catalog/l5/types.ts` has exactly `{id, path, title, wallCaption,
nextPath}`. `SCREENS` contains one row per screen below (42 screens, unique id and path) in this
order; the `wallCaption` is the exact `You are here: <caption>` text and `nextPath` is the exact
`Next` link target (`null` means no Next link; the last page uses `Back`/`Home`). A13 is the single
screen id `area-A13` at `/areas/A13`; there is no separate `a13` screen id.

| Screen id | Path | Title (exact) | Wall caption (exact) | Next path |
|---|---|---|---|---|
| `home` | `/` | Grow the Machine — The Part Wall | `the bare rail` | `/case-a` |
| `case-a` | `/case-a` | Case A — The bank goes quiet | `the gap between gateway and bank` | `/case-a/1` |
| `case-a-step-1` | `/case-a/1` | Action 1 · Start the payment at the checkout counter | `the gap between gateway and bank — pay counter` | `/case-a/2` |
| `case-a-step-2` | `/case-a/2` | Action 2 · Send the code while the bank is quiet | `the gap between gateway and bank — unknown lamp` | `/case-a/3` |
| `case-a-step-3` | `/case-a/3` | Action 3 · Prove nobody has been charged yet | `the gap between gateway and bank — twin books` | `/case-a/4` |
| `case-a-step-4` | `/case-a/4` | Action 4 · Make the bank answer normally again | `the gap between gateway and bank — rehearsal stage` | `/case-a/5` |
| `case-a-step-5` | `/case-a/5` | Action 5 · Make the bank approve the held payment | `the gap between gateway and bank — rehearsal bank hold and approve` | `/case-a/6` |
| `case-a-step-6` | `/case-a/6` | Action 6 · Ask the bank for the real answer | `the gap between gateway and bank — inquiry window` | `/case-a/7` |
| `case-a-step-7` | `/case-a/7` | Action 7 · Repeat the exact same confirm request | `the gap between gateway and bank — idempotency latch` | `/case-b` |
| `case-b` | `/case-b` | Case B — The confidential file | `the red room` | `/case-b/0` |
| `case-b-step-0` | `/case-b/0` | Step B0 · Make the owning merchant's sign-in usable (only if its password is unknown) | `the red room — preparing the third seat` | `/case-b/1` |
| `case-b-step-1` | `/case-b/1` | Step B1 · See the confidential file as the authorised reviewer | `the red room — red confidential room` | `/case-b/2` |
| `case-b-step-2` | `/case-b/2` | Step B2 · Try to see it as the wrong-role staff member | `the red room — role badge lock` | `/case-b/3` |
| `case-b-step-3` | `/case-b/3` | Step B3 · Look as the merchant it concerns | `the red room — one-way mirror` | `/case-b/4` |
| `case-b-step-4` | `/case-b/4` | Step B4 · Confirm the same record behind two different views | `the red room — marker on the payment` | `/areas/A13` |
| `areas-index` | `/areas` | All areas — the wall index | `the whole wall — all areas` | `/areas/A01` |
| `area-A01` | `/areas/A01` | A01 — Engine block & status board | `A01 — Engine block & status board` | `/areas/A02` |
| `area-A02` | `/areas/A02` | A02 — Switchboard & recipe cards | `A02 — Switchboard & recipe cards` | `/areas/A03` |
| `area-A03` | `/areas/A03` | A03 — Front desk & ID check | `A03 — Front desk & ID check` | `/areas/A04` |
| `area-A04` | `/areas/A04` | A04 — Pay counter | `A04 — Pay counter` | `/areas/A05` |
| `area-A05` | `/areas/A05` | A05 — Signal lamps & turnstile | `A05 — Signal lamps & turnstile` | `/areas/A06` |
| `area-A06` | `/areas/A06` | A06 — Twin books & balance beam | `A06 — Twin books & balance beam` | `/areas/A07` |
| `area-A07` | `/areas/A07` | A07 — Payout hatch, return chute & matching desk | `A07 — Payout hatch, return chute & matching desk` | `/areas/A08` |
| `area-A08` | `/areas/A08` | A08 — Two-key lock & ink strip | `A08 — Two-key lock & ink strip` | `/areas/A09` |
| `area-A09` | `/areas/A09` | A09 — Red confidential room & one-way mirror | `A09 — Red confidential room & one-way mirror` | `/areas/A10` |
| `area-A10` | `/areas/A10` | A10 — Printing press with a read-only guard | `A10 — Printing press with a read-only guard` | `/areas/A11` |
| `area-A11` | `/areas/A11` | A11 — Night watchman's alarm board | `A11 — Night watchman's alarm board` | `/areas/A12` |
| `area-A12` | `/areas/A12` | A12 — Rehearsal stage & fault levers | `A12 — Rehearsal stage & fault levers` | `/areas/A13` |
| `area-A13` | `/areas/A13` | A13 — Fireproof vault & time machine | `under the floor — Fireproof vault & time machine` | `/areas/A14` |
| `area-A14` | `/areas/A14` | A14 — Dials, switches & sync rail | `A14 — Dials, switches & sync rail` | `/areas/A15` |
| `area-A15` | `/areas/A15` | A15 — Badge rack, locks & sealed envelopes | `A15 — Badge rack, locks & sealed envelopes` | `/areas/A16` |
| `area-A16` | `/areas/A16` | A16 — Post office | `A16 — Post office` | `/areas/A17` |
| `area-A17` | `/areas/A17` | A17 — Four windows | `A17 — Four windows` | `/areas/A18` |
| `area-A18` | `/areas/A18` | A18 — Tool shelf: manual shelf & training room | `A18 — Tool shelf: manual shelf & training room` | `null` |
| `data-lab` | `/data-lab` | Data Lab — preparation only | `the workbench — Data Lab` | `/data-lab/actions/prepare-case-a` |
| `data-lab-action-prepare-case-a` | `/data-lab/actions/prepare-case-a` | Prepare timeout-on-confirm Sandbox payment | `the workbench — Prepare timeout-on-confirm Sandbox payment` | `/case-a` |
| `data-lab-action-reset-case-a` | `/data-lab/actions/reset-case-a` | Reset Case A preparation | `the workbench — Reset Case A preparation` | `/data-lab` |
| `data-lab-action-find-case-b` | `/data-lab/actions/find-case-b` | Find one confidential AML case | `the workbench — Find one confidential AML case` | `/case-b` |
| `states` | `/states` | If something goes wrong | `the tool shelf — If something goes wrong` | `/help` |
| `help` | `/help` | How to read this wall | `the tool shelf — How to read this wall` | `/notes` |
| `reset` | `/reset` | Reset progress | `the tool shelf — Reset progress` | `/` |
| `notes` | `/notes` | Notes and limits | `the tool shelf — Notes and limits` | `/` |

Unknown paths render the authored Not found block in `screens/00-shell-navigation.md`.

## Case A sequence (actions and verification ids)

| Step id | Path | Action | Verifier ids |
|---|---|---|---|
| `case-a-prep` | `/case-a#prep` | Preparation R1 → R2 → R3 (by hand) or Data Lab `prepare-case-a` | `case-a-ready` |
| `case-a-step-1` | `/case-a/1` | Start the payment at the checkout counter | `case-a-initiate` |
| `case-a-step-2` | `/case-a/2` | Send the code while the bank is quiet | `case-a-timeout` |
| `case-a-step-3` | `/case-a/3` | Prove nobody has been charged yet | `case-a-no-charge` |
| `case-a-step-4` | `/case-a/4` | Make the bank answer normally again | `case-a-healthy-scenario` |
| `case-a-step-5` | `/case-a/5` | Make the bank approve the held payment | `case-a-bank-approve` |
| `case-a-step-6` | `/case-a/6` | Ask the bank for the real answer | `case-a-resolved` |
| `case-a-step-7` | `/case-a/7` | Repeat the exact same confirm request | `case-a-replay` |

## Case B sequence

| Step id | Path | Action | Verifier ids |
|---|---|---|---|
| `case-b-prep` | `/case-b#prep` | B0 password reset (R7) or Data Lab `find-case-b` | `case-b-lookup` |
| `case-b-step-0` | `/case-b/0` | Make the owning merchant's sign-in usable | none (observational; no verifier card; prep `case-b-lookup` proves the fixture exists) |
| `case-b-step-1` | `/case-b/1` | See the confidential file as the authorised reviewer | `case-b-reviewer-list`, `case-b-reviewer-detail` |
| `case-b-step-2` | `/case-b/2` | Try to see it as the wrong-role staff member | `case-b-operator-denied` |
| `case-b-step-3` | `/case-b/3` | Look as the merchant it concerns | `case-b-merchant-row` |
| `case-b-step-4` | `/case-b/4` | Confirm the same record behind two different views | `case-b-same-record` |

## A13 sequence (inside `/areas/A13`)

| Step id | Path | Action | Verifier ids |
|---|---|---|---|
| `a13-action-1` | `/areas/A13#1` | Read the vault summary | `a13-vault-summary` |
| `a13-action-2` | `/areas/A13#2` | Read the access log, legal hold and maintenance areas | `a13-vault-controls` |
| `a13-action-3` | `/areas/A13#3` | Read the backup overview and runs list | `a13-backup-overview` |
| `a13-action-4` | `/areas/A13#4` | Read the failed delta and say what still passes | `a13-delta-status` |
| `a13-action-5` | `/areas/A13#5` | Find the newest passed restore drill | `a13-restore-drill` |
| `a13-action-6` | `/areas/A13#6` | Mark what this single host cannot prove | `a13-limits` |

## Area first-action verifiers

Each area page has one first action and one read-only verifier: `area-a01-jobs-outbox`,
`area-a02-routes`, `area-a03-merchants`, `area-a04-pay-summary`, `area-a05-transactions`,
`area-a06-journal-entry`, `area-a07-cashouts`, `area-a08-approvals`, `area-a09-aml-queue`,
`area-a10-aml-reports`, `area-a11-operator-cases`, `area-a12-fake-rails`, then A13 uses its
six `a13-*` verifiers (`a13-vault-summary`, `a13-vault-controls`, `a13-backup-overview`,
`a13-delta-status`, `a13-restore-drill`, `a13-limits`), then `area-a14-platform-settings`,
`area-a15-users`, `area-a16-communication`, `area-a17-portals`, `area-a18-guide`.

## Invariants checked by the catalog gate

- Screen ids and paths unique; every path resolves on direct load; `SCREENS` has all 42 rows above
  with the exact titles, wall captions and next paths.
- Every action block has six non-empty strings; `where` names the app + sign-in + menu path + direct
  link or says “this page”.
- No required action sits only inside a fold.
- Every step's `verifiers` array holds existing verifier ids; at least one verifier per behavioural
  action; purely observational detail is handled by the step's outcome verifier or shown as
  `NOT VERIFIED`. Step B0 has no verifier card and no invented verifier id.
- Every action block (Case A, Case B, A13) carries an authored `**Obstacles for this action:**`
  block inside its own section in `screens/03`, `05`, `06`; its `obstacles` array equals that
  action's authored bullets in order (an action with `none.` has `obstacles: []`). The flattened
  counts are 7 Case A, 7 Case B, 8 A13; no flat case-level obstacle list exists.
- Every area A01–A18 exists with one first action and two folds.
- Data Lab action ids are exactly `prepare-case-a`, `reset-case-a`, `find-case-b`.
- No screen text contains placeholder words, dead loopback ports 5101–5104, `PARITY`,
  `RUST_501`, `DEV-###`, or the retired joined AML/Compliance menu label.
