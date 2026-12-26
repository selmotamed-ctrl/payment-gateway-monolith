# Gate 1 — owner decision

Date: 2026-12-22 (round 3). Decided by the owner after Review 1 (`review-1.md`), the five A13 surprise drafts, and the updated surprise results.

## Decision

Prototype **L1 (One shop, one week)**, **L4 (What happened here? — Torn Slip)** and **L5 (Grow the Machine — Part Wall)**. L3 is the reserve; L2 is not prototyped (fidelity failure in Case A plus uniform bench template).

## Why these three against the intents

| Intent | L1 | L4 | L5 |
|---|---|---|---|
| I1 knows nothing | One shop-week story opens with an everyday payment and one carried slip; lay concepts appear only when the money meets them. | Starts from a real strange record, then gives a Reading Key before asking anything. | One wall begins at shop → gateway → bank; a part appears only when its pain is named. |
| I2 complete first | Case A/B, A13 and all 18 areas complete; fixes needed only for first-use terms and Home length. | Complete cases and A13; fix unsupported proof stat, UI claims and trim the 55-row key. | Complete cases and A13; fix menu labels, orphan-sweep claim, plate count and `reviewer_notes`. |
| I3 UAT never acts | Read-only sheets/slips, manual actions, automatic read-only pass evidence planned. | Pulls real records, Three Stories is a prediction, re-run is manual/read-only. | Predicts the missing part, then performs the real action; wall records only what was proven. |
| I4 both ways | By-hand opens first; Data Lab switch named with honest not-built state and exact future action. | By-hand opens first; Data Lab honestly absent for A13 and planned for cases. | By-hand opens first; Data Lab absent for A13, planned for cases. |
| I5 real difference | Forward carry: order is a week of the same money's history. | Backward diagnosis: evidence first, cause second, re-run third. | Missing-part growth: predict the pain, find the part, watch the wall fill. |
| I6 whole system | Home walking tour + Week; whole-system and A13 cover all areas. | Home evidence tape + A13; whole-system covers all areas. | One wall with all 18 outlines open; A13 adds vault/time-machine. |
| I7 pool beyond | Chose carbon-copy pad from 10 rated forms (low AI likelihood), not a numbered list/table. | Chose torn adding-machine slip from 10 rated forms (low AI likelihood). | Chose growing part wall from 10 rated forms (low AI likelihood). |
| I8 gates followed | Phase 1 stopped at Gate 1; fixes listed below before prototype. | Same. | Same. |

## Mandatory corrections before/during Phase 2 (from Review 1 + surprise review)

Apply to each pick, without weakening or dropping required facts/steps:

### All three
- Give the sign-in step as a real action (login fields/button for Admin, Merchant, Fake Rails as applicable) instead of only "signed in as".
- Name what a "checklist / confirmation" requires instead of open-ended wording.
- Define at first use every remaining term flagged by Review 1 (e.g. `Sandbox Live Mirror`, `session audience`, `slot`, `canonicalError`, `escrow`, `provider reference`, `P1`, `step log`, `wire log`, `TTL`, formats such as `CSV`/`MT940`/`CAMT.053`/`XLSX`/`XML`/`DOCX`, `SMTP`, `pg-native`, `Ed25519`, `KMS`, `Paged.js`, `substatus`, `OPEN_BREAKER`, `TTL`, `sandbox:write`, `checklist`), or replace jargon with plain words.
- Any confirm idempotency key needed for the replay must be known/visible to the tester (API path with an explicit chosen key is fine; do not require reading a page-generated key the UI does not show).
- Keep Data Lab honest: "Not working yet — built in Phase 4" with the specific action/why; never invent one for A13.
- No producer/evidence claims outside the truth pack; mark NOT VERIFIED when not verified.

### L1
- Fix first-use gaps: `velocity limits`, `link slot`, `AML` before definition, `append-only`, `pg-native`, `egress`/`pinned public egress`, `whitelisted`, `step log`/`wire log`, `merchant posture`/`daily ceiling`, `late-success handling`, `hold substatus`.
- Trim/restructure Home so the week strip + walking tour stay complete but do not read as a long text wall; keep all 18 areas and six promises.
- Ensure the page-path confirm key is visible or use the known-key API path surfaced clearly.
- Surprise fixes: `audit log` gloss before first use, define `ACL`, remove capability id `C-61` from tester-facing blocked wording.

### L4
- Remove the unsupported "828 admin/merchant logins verified" Proof number or source it; clarify the "one second later" framing vs the ~20 s timeout.
- Trim the 55-row Home Reading Key to terms actually used on the screen/next step, and gloss slip codes (`MISSING_REQUIRED_OUTPUT`, `provider reference`) before asking; add missing Reading Key terms (`screening`, `velocity limits`, `available slot`, `Finalizing`, `journal lines`, `chaos presets`, `Guide`, `Academy`, `Companion app`, `flows`, `CRM`/formats, `KMS`, `Sandbox Live Mirror`, `escrow`, `step log`/`wire log`, `session audience`, `COMPLIANCE`, `maker+checker`, `wildcard`, `MFA`, `ledger`, `scratch`, `manifest`, `pgos1`/`pgos2`, `plane ACL`, `audit`).
- Verify/replace unverified UI claims ("runs/catalog list contains …", "the screen's links match …") with what the truth pack proves or wording that tells the tester what to look for; keep click-through limits honest.

### L5
- Fix wrong admin menu labels in A13 surprise (`Operations → Backups` and `Operations → Object & Asset Storage` — verify against the real menu in the running app before printing any label), and remove/source the unsupported orphan-sweep-disabled claim.
- Fix plate count inconsistency (six vs seven Case A plates) and add the omitted `reviewer_notes` check in Case B.
- Fix first-use gaps: `finalize`, `substatus`, `OPEN_BREAKER`, `Ed25519`, `namespaces`/`pg-native`/`audit` before definition, `SMTP`, formats, `checklists`, `STR/LTR XML`/`PSP-M`/`AML-Q`/`AML-A`/`INC DOCX`, `Paged.js`, `sandbox:write`, `TTL`, `VERIFY phase`, `loopback`, `keyring`.
- Make the Home wall/tour readable without becoming a dense paragraph list; keep all 18 outlines open.
- Clarify literal example keys vs "your own key" in the API path.

## Still open (owner decision before Gate B)

Arabic scope for the new UAT (question 5 in `round-3/truth/questions.md`) — to be decided at Gate B with the chosen concept, without weakening the AGENTS EN/AR rule silently.
