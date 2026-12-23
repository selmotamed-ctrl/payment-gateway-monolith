# L3 — Play every part: "Four desks, one tray"

## The idea in a child's words
Imagine a wooden tray on rails between four desks: the buyer, the shop, the gateway staff and the bank. Only one person sits at the tray at a time. Each desk has its own metal stencil card with cut-out holes. You lay your card over the paper on the tray — you can only see what shows through your holes. The rest is solid metal, and written on the metal is **what you cannot see from here, and why**. When you finish, you slide the tray through the hatch to the next desk and that person puts their own stencil on the same paper. You never get to look over the wall. The wall is the lesson.

## The main teaching object: the Seat Stencil
Every screen is one seat's stencil laid over one shared record. It has four bands:

1. **Seat strip** — who you are, which app you are holding, signed in as whom, and where this step sits in the handover chain (for example "Buyer · after the shop handed over the link · before the bank answers").
2. **Through your holes** — the real app screen words, the six-fact action block, and what the tester does. Everything needed to act is here on the surface.
3. **Solid plate** — one to three lines: "From this desk you cannot see ___ because ___." The reason is the lesson; it is never decoration and never holds a required step.
4. **Hatch slip** — what physically crossed to the next desk (and what could not cross), plus the **Change desk** control. Changing seats re-masks the same record through the next stencil.

Under the surface sit two folds, closed by default: **How it works** (mechanism, what goes wrong without it, one worked number) and **Proof** (endpoint, request, response, database row, log line, code reference). No required action lives in a fold.

There is no neutral narrator screen anywhere. Even Home is the tray: the tester picks a stencil and walks a practice payment from desk to desk. A direct-linked step opens with its own stencil already laid on the tray, so it stands alone.

## Ten possible forms for the main teaching object

| # | Form | Typical-AI likelihood | Why it fits or does not |
|---|---|---|---|
| 1 | Four-panel split screen of one event | **High** | Turns the handover into a passive comparison grid; the eye scans all four and never has to act from inside one seat. |
| 2 | Relay baton with a tag each runner writes on | **High** | Carries a growing history, which is L1's idea; the "cannot see" side is weak. |
| 3 | **Seat Stencil over one shared page** (chosen) | **Low** | Physically blocks fields; the blocker is where the reason is written; one seat at a time; switching re-masks the same record. |
| 4 | Periscope with a bearing ring and a blind arc on the rim | **Low** | Good blind-angle picture, but the crank is a gimmick and the real app screens feel pasted inside it. |
| 5 | Telephone switchboard patchbay (one live extension) | **Medium-Low** | Strong handover, weak for showing actual screens and for the merchant-owner refusal in Case B. |
| 6 | Teller hatch with carbon-copy slips | **Medium-High** | Shows what crossed on a slip, but not what was hidden from the sender. |
| 7 | Restaurant serving pass between dining room, kitchen, till, manager | **Medium-High** | Clear handover, but gateway/operator/compliance seats map poorly, and "cannot see" becomes mere distance with no rule behind it. |
| 8 | Keyhole tour of one room from four sides | **Low-Medium** | Strong limited view, but sneaky tone, static, and no handover action. |
| 9 | Actor's prompt-book with torn pages ("not given to you") | **Low** | Good withheld-lines idea, but reading lines is passive; you do not act from a seat. |
| 10 | Locked shift-change drawer; only the handover page survives | **Medium-Low** | Good for gaps between shifts, weak for live three-way refusals (Case B) and lacks the "why" surface. |

## Choice and why
Form 3, the **Seat Stencil**, is chosen from the unlikely forms because:

- It makes the lane's must literal: the **solid plate** is where "what I cannot see from here" teaches the reason, written in the blocker itself rather than in a narrator.
- It forbids the neutral view by construction: only one stencil sits on the tray at a time; switching seats changes what the same record shows.
- It carries both cases without a second metaphor: Case A is the same payment seen by shop, buyer, gateway operator and bank; Case B is the same AML record seen through four stencils (compliance sees the confidential case, operator gets 403, merchant sees only `AML_HOLD`, the read-only check sees the flag).
- It scales to all 18 areas by asking two concrete questions of each: which desk opens this drawer, and what does its solid plate keep from the other desks?

## Main risk
The stencil can become a costume: repetitive "you cannot see this for security" plates (filler, not reason), and the real app action demoted below a metaphor. Mitigations baked into the script:

- The action block is always first inside **Through your holes**; the plate is at most three lines and must name a specific rule or consequence (no-tipping-off, maker≠checker, separate books, buyer needs only what is needed to pay).
- If nothing meaningful is blocked from a seat, the plate says so and names what that seat is trusted with instead of inventing a wall.
- Required steps never sit in a fold or on the plate. The plate never says "see fold for why" for anything needed to pass.
- The plate uses the same terms as the app; no second vocabulary.

## What this concept handles badly (and how the script stays honest)
- **Back-room and machine-to-machine areas** (A01 runtime/deploy, A13 backup/WAL internals, A18 Guide/Academy/tooling, crypto and CI gates): there is no natural "person at a desk". I assign back-room desks (deployer, backup operator, vault keeper, trainer) and mark the strain in `whole-system.md`; the solid plate turns into a "who is trusted with this and who is not" statement.
- **Single-actor loops** (password reset, own profile edit): the second hand is a machine; I use the Maildev inbox as a real second desk and mark it thinner.
- **Unverified app labels**: many admin pages are described in the truth pack without quoted labels. The script quotes only labels/endpoints present in the truth pack and uses functional wording elsewhere; Phase 3/4 must capture the missing exact on-screen words from the running apps. No label is invented here.
- **Readers who want one global dashboard**: by design there is none; Home is a map of who sees what, not an all-seeing console. An engineer looking for a neutral overview will have to walk the desks — that is the deliberate cost of the idea.

## Lane rules check
- **Must — "What I cannot see from here" teaches the reason:** every action step has a Solid plate with a specific reason; Case B is built entirely on refused views; every area in `whole-system.md` has its own plate.
- **Never — neutral narrator view as main screen:** Home is the tray with selectable stencils; no screen shows all seats at once as its main content. Side-by-side comparison appears only as a deliberate check inside a seat's step (Case B step 4), never as the frame.
- **Unit — a handover between people:** each step is one seat receiving the tray from a named previous seat and handing it to a named next seat; the Hatch slip states what crossed.
- **Tester's mental work — act from one seat then switch:** preparation and walk steps are written inside a named seat; switching is a physical **Change desk** action with its own six facts.
