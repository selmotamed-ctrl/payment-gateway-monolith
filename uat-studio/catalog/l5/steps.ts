import type { ScreenMeta } from "./types.ts";

// Canonical screen metadata transcribed from design/16-uat-redesign/build/data/steps.md.
export const STEPS_METADATA: ScreenMeta[] = [
  {
    "id": "home",
    "path": "/",
    "title": "Grow the Machine — The Part Wall",
    "wallCaption": "the bare rail",
    "nextPath": "/case-a"
  },
  {
    "id": "case-a",
    "path": "/case-a",
    "title": "Case A — The bank goes quiet",
    "wallCaption": "the gap between gateway and bank",
    "nextPath": "/case-a/1"
  },
  {
    "id": "case-a-step-1",
    "path": "/case-a/1",
    "title": "Action 1 · Start the payment at the checkout counter",
    "wallCaption": "the gap between gateway and bank — pay counter",
    "nextPath": "/case-a/2"
  },
  {
    "id": "case-a-step-2",
    "path": "/case-a/2",
    "title": "Action 2 · Send the code while the bank is quiet",
    "wallCaption": "the gap between gateway and bank — unknown lamp",
    "nextPath": "/case-a/3"
  },
  {
    "id": "case-a-step-3",
    "path": "/case-a/3",
    "title": "Action 3 · Prove nobody has been charged yet",
    "wallCaption": "the gap between gateway and bank — twin books",
    "nextPath": "/case-a/4"
  },
  {
    "id": "case-a-step-4",
    "path": "/case-a/4",
    "title": "Action 4 · Make the bank answer normally again",
    "wallCaption": "the gap between gateway and bank — rehearsal stage",
    "nextPath": "/case-a/5"
  },
  {
    "id": "case-a-step-5",
    "path": "/case-a/5",
    "title": "Action 5 · Make the bank approve the held payment",
    "wallCaption": "the gap between gateway and bank — rehearsal bank hold and approve",
    "nextPath": "/case-a/6"
  },
  {
    "id": "case-a-step-6",
    "path": "/case-a/6",
    "title": "Action 6 · Ask the bank for the real answer",
    "wallCaption": "the gap between gateway and bank — inquiry window",
    "nextPath": "/case-a/7"
  },
  {
    "id": "case-a-step-7",
    "path": "/case-a/7",
    "title": "Action 7 · Repeat the exact same confirm request",
    "wallCaption": "the gap between gateway and bank — idempotency latch",
    "nextPath": "/case-b"
  },
  {
    "id": "case-b",
    "path": "/case-b",
    "title": "Case B — The confidential file",
    "wallCaption": "the red room",
    "nextPath": "/case-b/0"
  },
  {
    "id": "case-b-step-0",
    "path": "/case-b/0",
    "title": "Step B0 · Make the owning merchant's sign-in usable (only if its password is unknown)",
    "wallCaption": "the red room — preparing the third seat",
    "nextPath": "/case-b/1"
  },
  {
    "id": "case-b-step-1",
    "path": "/case-b/1",
    "title": "Step B1 · See the confidential file as the authorised reviewer",
    "wallCaption": "the red room — red confidential room",
    "nextPath": "/case-b/2"
  },
  {
    "id": "case-b-step-2",
    "path": "/case-b/2",
    "title": "Step B2 · Try to see it as the wrong-role staff member",
    "wallCaption": "the red room — role badge lock",
    "nextPath": "/case-b/3"
  },
  {
    "id": "case-b-step-3",
    "path": "/case-b/3",
    "title": "Step B3 · Look as the merchant it concerns",
    "wallCaption": "the red room — one-way mirror",
    "nextPath": "/case-b/4"
  },
  {
    "id": "case-b-step-4",
    "path": "/case-b/4",
    "title": "Step B4 · Confirm the same record behind two different views",
    "wallCaption": "the red room — marker on the payment",
    "nextPath": "/areas/A13"
  },
  {
    "id": "areas-index",
    "path": "/areas",
    "title": "All areas — the wall index",
    "wallCaption": "the whole wall — all areas",
    "nextPath": "/areas/A01"
  },
  {
    "id": "area-A01",
    "path": "/areas/A01",
    "title": "A01 — Engine block & status board",
    "wallCaption": "A01 — Engine block & status board",
    "nextPath": "/areas/A02"
  },
  {
    "id": "area-A02",
    "path": "/areas/A02",
    "title": "A02 — Switchboard & recipe cards",
    "wallCaption": "A02 — Switchboard & recipe cards",
    "nextPath": "/areas/A03"
  },
  {
    "id": "area-A03",
    "path": "/areas/A03",
    "title": "A03 — Front desk & ID check",
    "wallCaption": "A03 — Front desk & ID check",
    "nextPath": "/areas/A04"
  },
  {
    "id": "area-A04",
    "path": "/areas/A04",
    "title": "A04 — Pay counter",
    "wallCaption": "A04 — Pay counter",
    "nextPath": "/areas/A05"
  },
  {
    "id": "area-A05",
    "path": "/areas/A05",
    "title": "A05 — Signal lamps & turnstile",
    "wallCaption": "A05 — Signal lamps & turnstile",
    "nextPath": "/areas/A06"
  },
  {
    "id": "area-A06",
    "path": "/areas/A06",
    "title": "A06 — Twin books & balance beam",
    "wallCaption": "A06 — Twin books & balance beam",
    "nextPath": "/areas/A07"
  },
  {
    "id": "area-A07",
    "path": "/areas/A07",
    "title": "A07 — Payout hatch, return chute & matching desk",
    "wallCaption": "A07 — Payout hatch, return chute & matching desk",
    "nextPath": "/areas/A08"
  },
  {
    "id": "area-A08",
    "path": "/areas/A08",
    "title": "A08 — Two-key lock & ink strip",
    "wallCaption": "A08 — Two-key lock & ink strip",
    "nextPath": "/areas/A09"
  },
  {
    "id": "area-A09",
    "path": "/areas/A09",
    "title": "A09 — Red confidential room & one-way mirror",
    "wallCaption": "A09 — Red confidential room & one-way mirror",
    "nextPath": "/areas/A10"
  },
  {
    "id": "area-A10",
    "path": "/areas/A10",
    "title": "A10 — Printing press with a read-only guard",
    "wallCaption": "A10 — Printing press with a read-only guard",
    "nextPath": "/areas/A11"
  },
  {
    "id": "area-A11",
    "path": "/areas/A11",
    "title": "A11 — Night watchman's alarm board",
    "wallCaption": "A11 — Night watchman's alarm board",
    "nextPath": "/areas/A12"
  },
  {
    "id": "area-A12",
    "path": "/areas/A12",
    "title": "A12 — Rehearsal stage & fault levers",
    "wallCaption": "A12 — Rehearsal stage & fault levers",
    "nextPath": "/areas/A13"
  },
  {
    "id": "area-A13",
    "path": "/areas/A13",
    "title": "A13 — Fireproof vault & time machine",
    "wallCaption": "under the floor — Fireproof vault & time machine",
    "nextPath": "/areas/A14"
  },
  {
    "id": "area-A14",
    "path": "/areas/A14",
    "title": "A14 — Dials, switches & sync rail",
    "wallCaption": "A14 — Dials, switches & sync rail",
    "nextPath": "/areas/A15"
  },
  {
    "id": "area-A15",
    "path": "/areas/A15",
    "title": "A15 — Badge rack, locks & sealed envelopes",
    "wallCaption": "A15 — Badge rack, locks & sealed envelopes",
    "nextPath": "/areas/A16"
  },
  {
    "id": "area-A16",
    "path": "/areas/A16",
    "title": "A16 — Post office",
    "wallCaption": "A16 — Post office",
    "nextPath": "/areas/A17"
  },
  {
    "id": "area-A17",
    "path": "/areas/A17",
    "title": "A17 — Four windows",
    "wallCaption": "A17 — Four windows",
    "nextPath": "/areas/A18"
  },
  {
    "id": "area-A18",
    "path": "/areas/A18",
    "title": "A18 — Tool shelf: manual shelf & training room",
    "wallCaption": "A18 — Tool shelf: manual shelf & training room",
    "nextPath": null
  },
  {
    "id": "data-lab",
    "path": "/data-lab",
    "title": "Data Lab — preparation only",
    "wallCaption": "the workbench — Data Lab",
    "nextPath": "/data-lab/actions/prepare-case-a"
  },
  {
    "id": "data-lab-action-prepare-case-a",
    "path": "/data-lab/actions/prepare-case-a",
    "title": "Prepare timeout-on-confirm Sandbox payment",
    "wallCaption": "the workbench — Prepare timeout-on-confirm Sandbox payment",
    "nextPath": "/case-a"
  },
  {
    "id": "data-lab-action-reset-case-a",
    "path": "/data-lab/actions/reset-case-a",
    "title": "Reset Case A preparation",
    "wallCaption": "the workbench — Reset Case A preparation",
    "nextPath": "/data-lab"
  },
  {
    "id": "data-lab-action-find-case-b",
    "path": "/data-lab/actions/find-case-b",
    "title": "Find one confidential AML case",
    "wallCaption": "the workbench — Find one confidential AML case",
    "nextPath": "/case-b"
  },
  {
    "id": "states",
    "path": "/states",
    "title": "If something goes wrong",
    "wallCaption": "the tool shelf — If something goes wrong",
    "nextPath": "/help"
  },
  {
    "id": "help",
    "path": "/help",
    "title": "How to read this wall",
    "wallCaption": "the tool shelf — How to read this wall",
    "nextPath": "/notes"
  },
  {
    "id": "reset",
    "path": "/reset",
    "title": "Reset progress",
    "wallCaption": "the tool shelf — Reset progress",
    "nextPath": "/"
  },
  {
    "id": "notes",
    "path": "/notes",
    "title": "Notes and limits",
    "wallCaption": "the tool shelf — Notes and limits",
    "nextPath": "/"
  }
];
