# UAT redesign: final plan

## 0. For the owner: how to run this

Save as `design/16-uat-redesign/final-plan.md`. Run **one phase per fresh session**.

| Order | Who | What you type | Then you |
|---|---|---|---|
| 0 | Strong agent with browser and test-server access | `Read design/16-uat-redesign/final-plan.md. Run Phase 0. AGENT=<name>` | Check the "Blocked" list |
| 1 | One session **per lane** (L1 to L5, at least four) | `Read design/16-uat-redesign/final-plan.md. Run Phase 1, lane L<n>. AGENT=<name>` | |
| 1R | A different agent | `Read design/16-uat-redesign/final-plan.md. Run Review 1.` | **Gate 1:** pick the scripts worth prototyping |
| 2 | One session per picked lane | `... Run Phase 2, lane L<n>. AGENT=<name>` | |
| 2R | A different agent | `... Run Review 2.` | **Gate A:** pick the concept |
| 3 | Your strongest agent | `... Run Phase 3. Chosen: L<n>.` | **Gate B:** approve the plan |
| 4 | Coding agent | `Read design/16-uat-redesign/build/IMPLEMENT.md and follow it.` | Review at checkpoints |
| 5 | Fresh strong agent | `Read design/16-uat-redesign/build/REVIEW.md and follow it.` | |

Separate sessions per lane matter. One agent writing every concept is what made round 2's concepts the same.

**Decisions made for you.** Change any line before running.

1. Pass/fail may be read automatically from the server, read-only.
2. A "copy" button for long values is allowed. It copies and does nothing else.
3. One-click sign-in is banned. The tester signs in by hand.
4. The by-hand path opens first. Data Lab is one click away.
5. Concept-stage text is English only. **Arabic scope is still your call before Gate B.**

---

## 1. Rules for every agent

Read sections 1 to 4, then only your phase. Ignore the other phases. Do not start them.

1. **Do one phase, then stop.** Silence is not approval. No phase starts without the owner naming it.
2. **Write only in your folder** (table below). Everything else is read-only. No commits unless your phase says so.
3. **Rust code and the running test server are the truth.** Old docs, old UAT text, earlier audits and this file's appendix are leads to check.
4. **Evidence or label.** Every claim has file and line, command and output, or screenshot. Otherwise write `NOT VERIFIED`.
5. **Never fake.** No mocked results, hidden features, skipped or weakened tests, invented button labels, or invented endpoints.
6. **Test server only** (see `deploy/`). Never production, real cards or real money. Never put a secret in a file or screenshot.
7. **Blocked means stop and say so.** If you cannot reach the test server, a browser or a needed file, report it first. Do not substitute guesses.
8. **Stuck or contradicted:** write the question in `questions.md` in your folder and stop that part.

| Phase | Writes only to (under `design/16-uat-redesign/`) |
|---|---|
| 0 | `round-3/truth/` |
| 1, 2 | `round-3/<AGENT>/L<n>/` |
| Review 1, 2 | `round-3/reviews/` |
| 3 | `build/` |
| 4 | product and UAT code, as each work package lists |
| 5 | `build/reviews/` |

---

## 2. The mission

A payment gateway's UAT is the only way a new engineer can understand the whole system and test all of it. Nobody is there to ask.

### 2.1 The owner's words (highest authority)

> the uat the way it delivers can be better, for an engineer that is unfamiliar with the system the wording and the description is as if you were dropped in the middle of a story that you dont know, act 1,2 im used to, they are not clear but i diduced clarity from what i got, however starting from the act 3 and on, the description is lacking, i explecitly asked that the tester should feel extreme intuitivity i want you to redesign the entire uat concept to be better and clear and easy to understand and grasp as butter, for an engineer the uat is the only way to grasp the entire system and know everything and test everything, so it has to be the best as possible, the delivery is full of junk and cards, i appreciate the attempt the way is tried can be improved by folds, make it better, by design the data lab should have its entire capablity working and functionnal in test server, why is it broken and nothing of it works, parity section is irrelavent in the post rust migration we dont have ts code base anymore, please start from scratch run an parallel audit and determine the best way the system could be eplained and tested even a child could look at it and grasp it, i dont care if it was designed as a game or whatever come up with something better new and outof the box

After round 2:

> the concepts diverges into the same content with a different ui [...] taking concise too strictly apparently it drops important information and critical steps [...] directly asking the user to do something that the data lab offers as an option is ok but not the only option as the user most either produce the required data by hand by following steps or it is the resulting data of prior tasks/scenes [...] the diversity of the ideas is till surface level there should be a large pool of ideas

### 2.2 Requirements (all mandatory; never drop, merge or reinterpret)

| ID | Requirement | Proven when |
|---|---|---|
| R1 | Start from scratch. Old acts, cards, wording and layout do not carry over. | Anything reused is listed with a reason the owner approved. |
| R2 | No mid-story. Each step stands alone and shows where it sits in the system. | Any step opened by direct link can be followed. No term appears before it is explained. |
| R3 | Each step says in everyday words: what this is, why it exists, what to do, what should happen, whether it passed, what to do if not. | The do-it test (section 4.8) passes. |
| R4 | Two depths: a plain surface, with engineering detail in folds (endpoint, request, response, state change, code path, logs). | Surface needs no code knowledge. Folds explain the mechanism without opening the repo. |
| R5 | No junk: no card walls, filler or decoration. | Every visible element helps the tester understand, act or judge. One obvious next action per screen. |
| R6 | The whole system, failure paths included. | Coverage matrix has no blank cells. |
| R7 | Data Lab works completely on the test server. | Every capability exercised end to end. Every failure has a root cause and a fix. |
| R8 | Remove **TypeScript-to-Rust migration** parity. | No migration-parity UI, scripts, docs or tests remain. Behaviour they alone covered is re-covered in Rust. Money parity checks (ledger, backup, storage) are real product features and **stay**. |
| R9 | Something new and out of the box that teaches better. | The owner picked it from genuinely different concepts. |

### 2.3 Intents

| ID | Intent |
|---|---|
| I1 | Assume the reader knows nothing about this system. |
| I2 | Complete first. Then remove clutter and repetition. Never remove a step, reason or fact to be shorter. |
| I3 | The UAT never acts for the tester. It guides; the tester does. |
| I4 | Wherever data or a fault is needed: a by-hand way (including results of earlier steps) **and** a Data Lab way. |
| I5 | Concepts differ in content, order and what the tester does, not only in layout. |
| I6 | A concept covers the whole system: home, one hard case, one unrelated next case. |
| I7 | Ideas come from a large pool (section 10) and go beyond it. |
| I8 | Agents follow instructions and wait at every gate. |

---

## 3. Why earlier rounds failed (do not repeat)

| What happened | Why | Rule now |
|---|---|---|
| Round 2's four concepts had the same six steps, check table, failure box and quiz question. Only the frame changed. | One session wrote all four, under one content outline, from shared text. | One session per lane. No shared outline, prose, HTML or CSS. Only facts are shared. |
| "Distance 6/6 between concepts" was reported anyway. | The author labelled its own concepts and counted the labels. | Difference is judged by another agent from plain text, then by the owner. |
| Instructions such as `Check Admin (:8080): link locked (slot hold), zero charge.` | Word limits. The reader must already know the screen, the menu, "slot hold" and what zero charge looks like. | No word limits on instructions. Use the action block (4.3). |
| A step said to replay a request using a key found in browser developer tools, with detail "in Fold 2". | Steps were compressed and pushed into engineering detail. | Everything needed to act is on the surface. Folds explain; they never hold a required step. |
| Cold readers passed all four, and the owner still found them lacking. | Readers were asked to describe the screen, not to do the task. | The do-it test (4.8). |
| Home pages were a 16-row list marked "Cataloged". | Effort went into one case. | Home must teach the system (4.6). |
| Every prototype had simulated "run it" buttons (round 1). | Demo habit. | Banned (4.5). |
| One agent produced about 650 KB of plans past the approval gate. | No hard stop. | One phase per session; folder limits. |

---

## 4. The content standard (binds every concept, plan and screen)

This fixes **what the tester must be able to get**, never the order, headings or look. Those belong to the concept.

### 4.1 The reader

A competent engineer, first day. Knows HTTP and databases. Knows nothing about payments, this product, its apps, its names or its ports. Has no one to ask. May arrive at any step by direct link.

Plain-words test: a child could say what is happening ("the shop asked the bank for money and the bank did not answer").

### 4.2 No word before its meaning

Keep one `terms` file. Per term: the word, a meaning of 5 to 12 plain words, a full meaning, the Rust reference.

- First use on any screen shows the short meaning beside the word, automatically. The full meaning opens on demand.
- One thing has one name everywhere. Never alternate "case", "ticket" and "claim", or "ledger", "books" and "journal".
- Every abbreviation, app name, role, state and code counts as a term. A port number is not a name: write "Admin portal" and link it.

### 4.3 The action block

Every action the tester performs gives all of these. The concept chooses how they look.

1. **Where:** app, signed in as whom, menu path, direct link.
2. **Do:** one physical action, with the exact label of the button or field.
3. **Enter:** exact values, or where to get each one.
4. **See:** what appears, in the screen's own words.
5. **Meaning:** why this matters, in one clause.
6. **If not:** likely cause and what to do.

Bad:
> Set edfali to timeout_on_confirm in Fake Rails (:8447).

Good (`‹ ›` marks values to read from the real app; never invent them):
> **Make the pretend bank go quiet.** *Fake Rails* is our stand-in for real banks, so no real money moves.
> Open [Fake Rails] → ‹menu name›. In the row ‹bank name›, choose ‹exact option label› and press ‹button label›.
> You see ‹exact confirmation text›. From now on this bank takes the request and never answers, like a real network failure.
> Still shows ‹old value›? ‹the real cause and fix›.

More than about five actions: group them under short goals ("Get a payment waiting", "Make the answer disappear", "Prove nobody paid twice"). Grouping never removes an action.

### 4.4 Two ways to get what a step needs

A step that needs existing data, a state or a fault says so first, in plain words: "You need one unpaid payment link."

- **By hand (opens first).** If an earlier step made it, name that item and link the step. Always also give the full way to make it from nothing, through real product screens or documented APIs. Never by editing the database.
- **Data Lab (quick).** A link to the exact Data Lab action, what to fill in and press, then "Data Lab just did these for you:" with the by-hand steps it replaced.

Rules:
- Data Lab replaces **preparation only**. The behaviour being studied is always triggered by the tester.
- Both ways end at the same visible "you are ready" check.
- Show one way at a time.
- Both must work a second time (unique names or a stated reset).
- A build-it procedure used in several places is written once as a **recipe** and shown inline where needed.
- If something cannot be made by hand, or has no Data Lab action, say so and why. Do not invent one.

### 4.5 The UAT never acts

Allowed: open a link, move between screens, open a fold, show a definition, copy a value, a prediction question before acting, read-only checks of real server state.

Banned: any control that seeds, creates, pays, approves, replays, resets, changes a fake bank, signs in, or runs a script. Also banned: "mark as done" boxes and pretend results.

### 4.6 Home teaches

Before the tester chooses anything, home makes these understandable, in the concept's own way:
- what a payment gateway does, with one everyday payment followed start to finish;
- who takes part (buyer, shop, gateway, bank, staff) and which app each uses;
- the few promises the system must keep (for example: never charge twice);
- every area of the system, each in plain words, and how they connect;
- where to start on day one, and how to jump anywhere.

A table of area names does not meet this.

### 4.7 Two depths and no repetition

- **Surface:** everything needed to understand, act, judge and recover. No code paths, raw JSON, SQL or headers, unless typing one **is** the action.
- **Fold "How it works":** the mechanism, what goes wrong without it, one worked number.
- **Fold "Proof":** endpoint, request, response, database change, `file:line`, log line.

Each explanation lives in **one** place. Elsewhere, give a reminder of one line or less with a link that opens it in place. That reminder is what lets a direct-linked step stand alone without repeating.

Cut: welcomes, praise, fiction, mascots, "seamless/robust", sentences that change nothing the reader knows or does. Keep: every reason, prerequisite and step.

Length is never a pass or fail measure.

### 4.8 The do-it test (replaces the cold-reader quiz)

A fresh agent, preferably a **weaker** model, gets only the UAT screens, a browser on the test server and the test accounts (handed over privately, never written into a file). No repo, plan or history.

1. It performs the step, by hand first, then again using Data Lab.
2. It logs every guess, every search around the screen, every unknown word, every mismatch between text and app.
3. It then answers, in its own words, teach-back questions written in Phase 0 that the author never saw.

**Pass:** completes both ways, zero guesses, correct answers. The author never grades. Fix and retest with a new reader.

First prove the test works: give one reader a copy with a required step deleted. If it does not report the gap, the test is invalid; change the reader.

---

## Phase 0: truth pack (facts only, no design, no prose to copy)

**Goal:** give every lane the same verified facts.

**First check access.** Open the test server in a browser. If you cannot, stop and tell the owner what is needed.

**Run these as parallel subagents** (separate passes if you cannot), changing no product code:

1. **System mapper:** every capability, endpoint, role, payment state and transition, failure path, background job, integration and admin action.
2. **Newcomer:** no code. Use the current UAT in a browser. Log every confusion, unknown term and dead end.
3. **Data Lab investigator:** every control on the test server: symptom, root cause (`file:line`), fix.
4. **UAT inventory:** what is shown and tested today; everything migration parity touches.
5. **Test environment:** services, addresses, accounts (names only, no secrets), seed data, reset, browser tooling.

Check their key claims yourself. Write in `round-3/truth/`:

| File | Contents |
|---|---|
| `audit.md` | Findings with evidence |
| `coverage-matrix.md` | ID, capability, code location, UAT step, test, work package, status (last four may be empty now) |
| `areas.md` | Every system area in facts and fragments |
| `terms.md` | All terms (4.2) |
| `case-a.md` | **Hard case:** the bank does not answer during a payment, so the result is unknown, then gets resolved, then the same request is repeated |
| `case-b.md` | **Unrelated case:** confidential anti-money-laundering data stays hidden from the wrong role and from the person it concerns |
| `teach-back.md` | 6 questions with answers per case. **Lane agents must not open this.** |
| `questions.md` | Blockers |

Each case file is a **walked route, actually performed**: every action with the six action-block facts (4.3), screenshots, both ways to prepare (4.4), expected state after each action, and every failure you hit. If a route cannot be performed because something is broken, record exactly where and why. If Rust shows the case differs from the description above, follow Rust and tell the owner.

**Stop.** Report blocked and unverified items first.

---

## Phase 1: scripts (text only, no HTML)

A script is cheap to reject. Its job is to show a different way of **teaching**.

**Read:** sections 1 to 4, your lane, section 10, and `round-3/truth/` except `teach-back.md`.
**Never read:** other lanes, `1214/`, `helium/`, round 2 output, old UAT text. They will pull you toward what already failed.

### Lanes

Obey your lane's **must** and **never**. Invent everything else.

| Lane | Big idea | Unit of learning | Tester's mental work | Must | Never |
|---|---|---|---|---|---|
| **L1 One shop, one week** | You run a small shop; the same money follows you as trouble arrives. | A day in the business | Carry one payment forward and see what each event does to it | Reuse earlier results as the natural by-hand way; show the money's history growing | Open with rules or definitions lists |
| **L2 Break the promise** | The gateway makes promises; try to make it break each one. | A harm that must not happen | Guess how a naive design fails, then attack the real one | Do one calm normal payment first; show what the defenders see (logs, alerts, records) | Present the naive design as running code |
| **L3 Play every part** | You are the buyer, then the shop, the bank, the operator. | A handover between people | Act from one seat knowing only what that seat can see, then switch | Make "what I cannot see from here" teach the reason | A neutral narrator view as the main screen |
| **L4 What happened here?** | Start from a strange result and work back. | A puzzle built from real records | Read evidence, choose the cause, then reproduce it to prove it | Give every word and query needed to read the evidence before asking | Require a record the tester has no way to create |
| **L5 Grow the machine** | Begin with shop → gateway → bank; each part is added only when something hurts. | A missing part and the pain it causes | Name what is missing, then find it in the real system | Keep one picture that grows and always shows where you are | Lock areas so a senior engineer must go in order |

**Invent beyond the lane.** Before writing, list 10 possible forms for your lane's main teaching object (not one of them "a numbered list beside a table"). Mark how likely a typical AI is to suggest each. Choose from the unlikely ones, and say why it teaches better. Borrow from section 10 or bring your own.

### Deliverables in `round-3/<AGENT>/L<n>/`

1. `idea.md` (one page): the idea in a child's words, the 10 forms, your choice, main risk, what this concept handles badly.
2. `script.md`: exactly what the tester reads, sees and does, **in order**, for home, Case A and Case B, meeting all of section 4. Describe pictures in words: what is shown and what changes. Choose your own headings. Include failure and blocked wording.
3. `whole-system.md`: every area from `areas.md`, with how it is taught under **your** idea and the first action the tester takes there. Mark where the idea strains. "Same as above" is not allowed.

**Self-check before stopping:** every fact in both case files is present; every term is explained at first use; no action lacks one of the six facts; no required step sits in a fold; no sentence explains the same thing twice.

**Stop.**

### Review 1 (different agent)

Write `round-3/reviews/review-1.md`.

1. **Fidelity:** walk each script against the case files. List missing, wrong or invented items. Any one fails the script.
2. **Novice:** read in script order. List every guess and unknown word.
3. **Difference:** strip headings and names, then compare every pair. Answer for each: is the order different? Is the main object different? Is the tester's thinking different? Two or more "no" means the pair is the same concept; say which is weaker.
4. **Surprise test:** pick one area other than the two cases and name it. Ask each lane (new session, same lane) to write it in full. A lane that falls back to plain lists fails to scale.
5. Table of results, strengths, weaknesses, and your recommendation.

**GATE 1: the owner picks which scripts to prototype.** Two or three is enough.

---

## Phase 2: clickable prototypes (picked lanes only)

Keep your script's content and order. Fix what Review 1 found.

**Build** `index.html` in your folder: one self-contained file, works offline, own HTML, CSS and JavaScript written from scratch.

- Addresses `#home` → `#case-a` → **Next case** → `#case-b`. Each works when opened directly.
- Links to the real test-server apps, so the do-it test can run.
- Working definitions, folds and by-hand / Data Lab switch.
- Failure and blocked wording reachable at `#states`, not as demo toggles on the screens.
- No invented results. Where real checking will later appear, say what the tester should look for in the real app.
- If Data Lab cannot do something today, say "Not working yet" with the reason.
- No card walls, emoji or decoration. Readable contrast, visible keyboard focus, no sideways scroll at 1440 px and 390 px.
- The first screenful shows where you are and what to do next. Long pages are fine; hiding needed steps is not.

**Check and paste output into `checks.txt`:** no page errors; all links resolve; screenshots of each address at both widths; list of every button, form, network call and event handler, proving none is banned by 4.5.

Write `README.md` (one page, problems first). **Stop.**

### Review 2 (different agent)

Run the do-it test (4.8) on Case A and Case B of each prototype, including the deleted-step check. Where the prototype honestly says a Data Lab action is not working yet, test by hand only and record it. Then ask a fresh reader of home only: what does this system do, who is involved, what must never happen, where do you start? Recheck 4.5 yourself. Write `round-3/reviews/review-2.md` with the transcripts.

**GATE A: the owner chooses a concept or a mix.** No one else chooses.

---

## Phase 3: build plan (strongest agent; no product code)

The builder will be weaker than you, take the easiest reading of anything vague, and may claim success it did not earn. Leave it no design decisions.

Write in `build/`:

| File | Contents |
|---|---|
| `plan.md` | Entry, navigation, progress, reset, order of work, traceability from each R and I to packages |
| `screens/` | Every screen: purpose, **exact on-screen text**, controls, folds, states (empty, loading, passed, failed, blocked), test data, expected result |
| `data/` | Terms, areas, recipes, steps. Each explanation written once. |
| `coverage-matrix.md` | Every row filled |
| `work-packages/WP-NN-name.md` | See below |
| `gates/` | Acceptance tests and scripts, written by you |
| `IMPLEMENT.md`, `REVIEW.md`, `tracker.md`, `questions.md` | See below |

Also required:
- How the server itself decides pass or fail from real state, for every step where possible.
- A fix for every Data Lab capability, with its root cause.
- Exact files and lines removed for migration parity, and the Rust test that replaces each lost check.
- You write **all** user-facing text. The builder writes none.

**Each work package:** goal; requirement and coverage IDs; dependencies; files to read, create, change, delete; exact types, signatures, endpoints, data shapes and text; what must not be touched; gate commands with expected output; browser steps with expected results; evidence to save; when to stop and ask. Small enough to finish in one session. Never "TBD", "as needed", "etc." or "similar to".

**Order:** Data Lab fixes first. Then one complete end-to-end screen slice, followed by an owner checkpoint. Then the rest by area.

**Gates** cover build, lint, tests, real browser runs, a search for mocks and skips, banned controls, terms before use, and the do-it test. Run each against today's code; it must fail for the right reason. A gate that cannot run has failed.

**Attack your plan:** a fresh subagent with only the repo and `build/` lists every place it would have to guess and every way to pass a gate without doing the work. Fix all; repeat with a new one until none remain.

**GATE B: owner approves.** Then commit `build/` and record the hash.

## Phase 4: build (`IMPLEMENT.md` must say)

One package at a time, in order. Run its gate. Paste real output into `tracker.md`. One commit per package. Never edit the plan or gates. Never weaken a test. Never rewrite on-screen text. If the plan is wrong or unclear, write in `questions.md` and stop that package. Stop at checkpoints.

## Phase 5: review (`REVIEW.md` must say)

Trust nothing in the tracker. Diff plan and gates against the approved commit. Rerun every gate. Compare each commit with its package's file list. Do-it test **every** step. Check every coverage row. Exercise every Data Lab capability. Search for mocks, hardcoded results, skipped tests and parity leftovers. Verdict per requirement with evidence. Failures become new packages; repeat until all pass.

---

## 10. Idea pool (fuel, not a menu)

Combine, bend, reject or surpass. Ideas must teach; theme that does not explain the system is junk.

**Main teaching object**
1. Money passport: one payment collects a stamp at every place it passes.
2. Two notebooks, ours and the bank's, with the differences circled.
3. The same moment as five people see it, side by side.
4. Before and after of real records, with only changed lines lit.
5. A real request annotated field by field: what breaks if this one is missing?
6. Money as coins in labelled jars; coins move, never appear or vanish.
7. Timeline with a visible gap where nobody knows the answer.
8. State map where the current place is lit and illegal moves are walls with reasons.
9. A receipt that rewrites itself as the payment changes.
10. Incoming envelope plus the rulebook: accept, hold, refuse or escalate, and by which rule.
11. A promise, then the exact records that would prove it broken.
12. Comic strip in the right order and the wrong order; spot where money goes missing. Diagrams only.
13. A phone-call transcript between the systems, with silences shown.

**What the tester does**
14. Predict, act, compare, then say why in one sentence.
15. Play the bank: choose to answer, stall, answer twice or answer late.
16. Find the forged item among genuine ones before the system does.
17. Put shuffled events in order, then run them to check.
18. Pick the naive fix you would have written; watch why it fails.
19. Fill a three-blank sentence: "Because ___, the gateway ___, so ___."
20. Diagnose a ticket from staff using only the screens staff have.
21. Change one condition from the last run and say what will differ.
22. Ask for something as the wrong person and read the refusal.
23. Teach it back: write the reply to a shop owner asking "was my customer charged?"

**Shape of the whole journey**
24. Smallest complete payment first; each round removes one comfortable assumption.
25. A shift queue where each ticket uses what the last one made.
26. Everything on the table from day one; understanding connects it.
27. A map that fills with what you have proven (nothing locked).
28. Incident drill: alarm, investigate, then a twist.
29. Field guide with one short issue per area, each ending in a bench exercise.
30. Aircraft-style "challenge and response": expected, observed, never self-ticked.

**Ways to make it click**
31. An everyday comparison, then exactly where the comparison stops being true.
32. Follow one odd amount (for example 37.500) so you can recognise it everywhere.
33. Zoom: whole system → this area → this moment, same picture.
34. "What would the shop owner say now?" after each step.
35. A "the night it went wrong" opening, then you prevent it. Invented story, so label it and keep it to two lines.

---

## Appendix: leads from earlier agents (verify; do not trust)

- Current UAT: about 18 acts, 80 steps, 550 checks; manual pass ticks; no direct links.
- Data Lab: 27 actions, reported 0 working as deployed. Reported causes: the released service ships without the repo or `cargo` (`pgctl/src/service_uat.rs`); no server-side credentials; request shapes drifted from the Rust API; reset SQL uses invalid values; dry-run always reports success; one seed action is not allowlisted.
- Stale addresses `localhost:5101-5104` in `uat-studio/server/db.ts`; real ones are in `deploy/deploy.local.env`.
- Fake Rails: nginx returns the web page instead of the `/ready` answer; presets and rail code in Data Lab do not match the Rust ones.
- Delta backups need PostgreSQL `summarize_wal=on`.
- Reported sizes: 672 core routes, 14 payment states, 20 bank families, 10 roles, 16 areas and 60 capabilities.
- Reported product limits to teach honestly: Excel statement parsing unavailable; server PDF not configured; regulatory report schemas provisional; sandbox dispute screen can only resolve as won.
- Deployed release was older than the repository head. Record which you test.
- Earlier agents could not reach the test server from their sandbox, so live claims may never have been checked.