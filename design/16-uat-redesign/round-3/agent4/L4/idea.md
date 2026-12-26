# L4 — "What happened here?" — Idea

## The idea in a child's words

A machine prints a small slip of paper with something strange on it — a payment that says **UNKNOWN**, a shop row that says **AML_HOLD** but nothing else, a backup that says **healthy** while its delta run says **failed**. The bottom of the slip is torn off, right where the reason should be: "…because ______."

Before you are allowed to guess, you get a **Reading Key**: every word on the slip explained in plain words, and the exact door, page and read-only query where the rest of the records live. You go to the real apps and pull the real records (the bank's row, the shop's row, the books, the logs). You line them up and pick which of three stories fits every record — the other two stories must break on a record. Then you go back and **re-run the thing** to make the slip happen again (or make the fix/refusal happen again) and watch the records agree with you.

You never make up a record. Every record is already on the test server, or one you create yourself in the real product (or, where built, Data Lab prepares it first).

## Ten possible forms for the main teaching object

None is "a numbered list beside a table". "Typical-AI likelihood" means how likely a generic coding agent asked for this lane would pick that form.

| # | Form of the main teaching object | Typical-AI likelihood | Note |
|---|---|---|---|
| 1 | Detective pinboard with red string joining suspect cards | **High** | Instantly recognisable, mostly decoration; the string does not say which record proves what. |
| 2 | Evidence locker of sealed bags with chain-of-custody tags | **Medium** | Good smell of proof, but opening bags is just clicking accordions. |
| 3 | Autopsy sheet on one payment with a chalk outline and cause-of-death line | **Medium** | Treats every puzzle as a death; awkward for positive proofs and configuration. |
| 4 | "Spot the liar" lineup of conflicting system statements | **Medium** | Pulls toward "one of them is lying", when usually every record is true and only partial. |
| 5 | **A torn adding-machine slip (printout) with the cause clause ripped off** | **Low** | The tear is literally the unknown; repairing it with real record strips is the work. |
| 6 | Before/after receipt with the changed lines inked red | **Medium** | Strong for edits, weak for "what is missing?" |
| 7 | Fault-tree control panel with dials and verdict lamps | **High** | Becomes a dashboard of labels to read, not records to pull. |
| 8 | Timeline with a visible blank gap where nobody knows the answer | **Medium–High** | Close cousin; ends up as a single-column list of events. |
| 9 | Damaged flight-recorder black box decoded byte by byte | **Low** | Suggests forensic decoding, but feels like a gadget; not reusable for business screens. |
| 10 | Tray of six mismatched record shards that snap into one strip | **Low** | Physical and specific, but the "snap" is fiddly; better as one step of #5. |

## Choice

**Form 5 — The Torn Slip** (a real system printout with a torn cause clause), with form 10's "join the shards" as the Evidence Pull: each retriever adds a strip of real record to repair the slip.

I choose it because it is unlikely, it is not decoration, and it makes the lane's rules physical:

- The strange result is the first thing on screen — a quoted real fragment, not a story wrapper.
- The tear is a permanent, visible **? because ______**; the tester cannot finish the sentence until records are pulled. The wrong endings ("the bank declined", "the operator is broken") stay visible as **Three Stories** and each must be killed by a real record.
- The **Reading Key** sits above the question, never after it: every word, every exact direct link, menu path and read-only query is readable *before* the tester is asked to choose or act. Nothing needed is buried in a fold.
- The **Re-run** is literal: the tester repeats the real action (resend the same confirm; attempt the read from the wrong seat; request a delta report) and watches the slip print again or the refusal repeat.
- The same object works for every area: each area keeps its own real strange record (a refusal message, a counter, a failed job, a quarantined file, an empty list that should have rows) and its own Reading Key.

## Main risk

The idea can turn into a **guess-the-riddle or detective theatre** if the Three Stories are too vague or the evidence pulling is tedious query work for its own sake. The guard is strict:

- Every wrong story must be contradicted by a named record the tester actually opened.
- Every query needed is supplied before the question, read-only, with exact table/URL/menu; no hidden "gotcha" steps and no testing record that the tester has no way to create.
- No fiction, no "culprit", no handcuffs, no mascots. Labels stay plain: **Slip**, **Reading Key**, **Pull**, **Three Stories**, **Re-run**.
- Where a record cannot be safely reproduced on the test server (external provider certification, multi-host restore, destructive resets), say **Strain** and use a read-only proof or an honest product-limit refusal instead of faking a re-run.

## What it handles badly

- **Quiet configuration and support surfaces with no odd result**: shared UI components, Guide/Academy content, styling, static docs. Forcing a "mystery" there would be fake. The idea bends to a **difference slip** (a visible mismatch between two real screens or a real refusal like a 401/403) or admits it is a **read-only tour with a check**, and is marked as strain.
- **External or privileged limits**: official-provider certification, attested testing-server onboarding, real Google OAuth/SMS, multi-host deploy and two-host DR drills. The slip is the honest refusal or documented limit (`SERVER_PDF_NOT_CONFIGURED`, `XLSX_PARSER_UNAVAILABLE`, `REPORT_SCHEMA_NOT_CONFIRMED`, `googleEnabled:false`, `enabled:false`), and there is no way to reproduce the missing external half — the idea says so plainly.
- **Destructive fault injection**: some area puzzles need a broken backup, a stalled worker or a wrong-plane boot. If making the fault would require operator secrets or damaging shared data, the tester gets a read-only record and a `pgctl`/SQL command in the Proof fold (clearly marked not required to act), never a pretend "simulate failure" button.
