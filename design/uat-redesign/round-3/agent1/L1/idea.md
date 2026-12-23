# L1 — One shop, one week

## The idea in a child's words

You run a small shop for one week. On Monday you put a carbon-copy pad on the counter. When a customer pays 125.0000 LYD, you write it on the top slip. Every machine that touches that money slides a new carbon copy under the same slip: the buyer's page, your shop screen, the gateway's record, the pretend bank's transaction, the money book's journal entry. If something goes wrong, a stamp or a clip is added; nothing is erased. You carry that one slip from Monday to Friday and watch its stack of copies grow. On Friday a sealed copy about a very large sale at another stall in the same market must stay sealed from the wrong eyes.

## Ten possible forms for the main teaching object

1. **Till roll that rewrites itself on every change.** Continuous printed roll; lines are appended, old lines stay. Typical AI likelihood: **High**.
2. **Payment passport.** One slip collects a stamp at each stop (checkout → gateway → bank → ledger). Typical AI likelihood: **High**.
3. **Three columns: what we see, what the bank sees, what the buyer sees.** Differences get circled. Typical AI likelihood: **High**.
4. **Vertical timeline with a visible silent gap for the unknown.** Typical AI likelihood: **High**.
5. **Moving coin on a board-game loop** around shop, gateway, bank, ledger; trouble spaces hold the coin. Typical AI likelihood: **Medium**.
6. **Order ticket on a kitchen rail**, clipped, punched and moved from station to station as the day runs. Typical AI likelihood: **Low**.
7. **Owner–bookkeeper text-message thread** across the week, with the bookkeeper quoting records back. Typical AI likelihood: **Low**.
8. **Five-layer carbon-copy pad**: each station leaves its own copy under the same slip, including one sealed compliance copy. Typical AI likelihood: **Low**.
9. **Parcel-tracking page for the money**, with scans and "exception" notices. Typical AI likelihood: **Medium**.
10. **Shop till drawer with labelled compartments** (today, waiting at bank, settled, sealed) into which the same payment slip moves. Typical AI likelihood: **Medium**.

## My choice: the five-layer carbon-copy pad

I chose an unlikely form, form 8. It teaches three things that a plain timeline or receipt roll cannot:

- **History grows physically.** `UNKNOWN` does not get replaced by `SUCCEEDED`; a new copy and stamp are laid on top while the old `UNKNOWN` sheet stays underneath. That is exactly how the system keeps evidence: attempt step logs, outbox, append-only ledger and audit.
- **Each layer has an owner and a visibility boundary.** The buyer copy, shop copy, gateway copy, bank copy, money-book copy and sealed compliance copy map to real artefacts. The same picture makes Case B obvious: the shop owner's copy never contains the confidential AML fields, and staff without AML authority get no copy at all.
- **Reuse is natural.** The tester keeps the same link, attempt reference, bank transaction and confirm idempotency key from one day to the next instead of recreating everything. Every action adds to the same slip, so "use what the last step produced" is the obvious way to work.

The pad is never a table, a card wall or a tick-list. Each day page shows one task block and states what grew on the slip; the server's read-only checks stamp the day, never the tester.

## Main risk

The pad can become decoration if the script does not make the tester read the new copy and compare layers at each step. This script handles that by making "What grew on the slip" and the read-only pass line part of every action, and by making the two cases prove confidentiality and single-charge using the copies themselves. A second risk is the word "one shop": Case B must use another merchant's real seeded confidential case and three different seats (authorised reviewer, unauthorised staff, merchant owner), so the story explicitly uses "another stall in the same market's shared back office" rather than pretending it is the same merchant. A third risk is the metaphor hiding the automated machinery behind the counter; the rooms around the shop carry workers, approvals, backups and deployment honestly as back rooms rather than as money events.

## What this concept handles badly

- Areas with no single shop money event in their week — deployment topology/firewall, backups and remote DR, Evolution toggles, report authoring, incidents and the Guide/Academy — only fit as "back rooms around the shop", and the strain shows there. They are taught as connected rooms, not as days; see `whole-system.md`.
- Long-running or scheduled behaviour (the 24-hour stale-`UNKNOWN` escalation, scheduled backups, statement cron) cannot be waited out inside a shop day. Those are shown with existing seeded state and read-only evidence, not by waiting.
- Full role/authority combinations, multi-merchant isolation beyond the three seats tested in Case B, and official-provider or two-host DR paths are not naturally exercised by one slip; they are explained and checked read-only/at build gates.
- It is not a natural fit for a tester who wants to jump straight to a technical API check without the story; direct links work, but the copy metaphor is unnecessary weight there.
