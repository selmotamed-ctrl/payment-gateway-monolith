- namespace seperation  --
- review the three concepts of 1214


# original prompt
two agents was provided the plan propmt below 

```md
# Payment gateway UAT redesign: planning prompt

Run this with your strongest agent, in a fresh session at the repo root:
`Read design/16-uat-redesign/1214/planner-prompt.md and follow it.`

## Your role

You are the architect for a redesign of this payment gateway's UAT. You audit, design, plan, and later review. You do not write product code.

A less capable coding agent will build from your plan. It has none of your context, will take the easiest reading of anything vague, and may report success it did not earn. Your plan must leave it no design decisions to make and no way to pass a gate without doing the work.

## The problem

For an engineer who has never seen this system, the UAT is the only way to understand it, learn everything it does and test all of it. Today it fails at that:

- It reads as if you were dropped into the middle of a story. Acts 1 and 2 are unclear (I only follow them because I am used to them). From Act 3 on it is worse.
- It is full of junk and cards.
- Data Lab should work completely on the test server. It is broken.
- The parity section is obsolete. The TypeScript codebase is gone since the Rust migration.

Success: an engineer on day one, with nobody to ask, understands the whole system and has tested all of it. Even a child could follow what is happening on screen.

## Requirements

All are mandatory. Never drop, shrink, merge or reinterpret one. If one is wrong or impossible, stop and ask me.

| ID | Requirement | Proven when |
|----|-------------|-------------|
| R1 | Start from scratch. Redesign the concept; acts, cards, wording and layout do not carry over by default. | Anything reused is listed with a reason I approved. |
| R2 | No mid-story. Each step stands alone and shows where it sits in the whole system. | Any step opened by direct link can be followed. No term appears before it is explained. |
| R3 | Extreme intuitiveness. Each step says in everyday words: what this is, why it exists, what to do, what should happen, whether it passed, what to do if not. | Every step passes the cold-reader test. |
| R4 | Two depths. A plain surface, with engineering detail in folds: endpoint, request and response, state change, code path, logs. | The surface needs no code knowledge. The folds explain how it really works without opening the repo. |
| R5 | No junk: no card walls, filler or decoration. Folding is the right instinct; do it far better. | Every visible element helps the tester understand, act or judge. Each screen has one obvious next action. |
| R6 | Complete coverage of the system, failure paths included. | The coverage matrix has no blank cells. |
| R7 | Data Lab works completely on the test server. | Every capability is exercised end to end there. Every current failure has a root cause and a fix. |
| R8 | Remove parity. | No parity UI, scripts, docs or parity-only tests remain. Behaviour covered only by a parity test is re-covered against Rust. |
| R9 | Something new and out of the box: a game, a map, a simulator, anything that teaches better. | I picked it from genuinely different prototypes. |

**Cold-reader test.** A fresh agent sees only the screen: no repo, plan or history. It must say what the step is for, what it will do, what should happen and how it will know it passed. A wrong answer or a guess fails the step. Fix the screen and retest with a new reader. The author of a step never grades it.

## Ground rules

- The Rust code is the source of truth. Old docs and current UAT text are unconfirmed.
- Every claim carries evidence: file and line, command and output, or screenshot. Otherwise label it "not verified".
- Never accept mocked or hardcoded results, hidden or disabled features, or skipped or weakened tests.
- Use only the test server. Look for its details in `deploy/`; ask me only if they are missing. Never production, real cards or real money. No secrets in any file or screenshot.

## Step 1: parallel audit

Run these as parallel subagents (separate passes if you cannot), changing nothing:

1. **System mapper:** from the code, every capability, endpoint, role, payment state and transition, failure path, background job, integration and admin action.
2. **Newcomer:** no code access. Uses the current UAT in a browser and logs every confusion, undefined term and dead end, by act and step.
3. **Data Lab investigator:** every control on the test server, with symptom, root cause and fix.
4. **UAT inventory:** what is shown and tested today, and everything parity touches.
5. **Test environment:** deploy, configuration, services, seed data, reset, and browser test tooling.

Check their key claims yourself. Write `audit.md` and `coverage-matrix.md`. Matrix columns: capability ID, capability, code location, UAT step that explains it, test that proves it, work package, status.

## Step 2: concepts

Propose three concepts that differ in how a person learns, not just in looks. At least one lets the tester trigger a real action and watch it travel through the system. For each give the idea, its main risk, a clickable prototype of the same hard flow from Act 3 or later, and its cold-reader result. Compare them against R2 to R6 and recommend one.

**GATE A: stop. I choose.**

## Step 3: detailed design

For the chosen concept, specify in `plan.md` (split into `screens/` if long):

- entry point, navigation, progress and reset
- every screen and step: purpose, **the exact on-screen text**, controls, fold contents, states (empty, loading, passed, failed, blocked), test data, expected result
- how the system itself decides pass or fail from real state, wherever possible, not a tester ticking a box
- the fix for each Data Lab capability
- the exact files and lines removed for parity
- a glossary

You write all user-facing text. The coding agent writes none.

## Step 4: work packages and gates

Write one `work-packages/WP-NN-name.md` per task, small enough to finish and verify in one session:

- goal, requirement IDs, coverage IDs, dependencies
- files to read first; files to create, change and delete
- exact changes: types, signatures, endpoints, data shapes, text
- what must not be touched
- the gate: commands with expected output, browser steps with expected results, evidence to save
- when to stop and ask

Nothing may say "TBD", "as needed", "etc." or "similar to WP-02".

Fix Data Lab before the screens that depend on it. Make the first UI package one complete end-to-end slice, and mark a review checkpoint after it so design drift is caught early. Mark any other checkpoints you want.

**Gates.** You write the acceptance tests and gate scripts before handoff, in `gates/` (or list their paths in `gates/README.md`). The coding agent runs them and may not edit them. Run each against today's code to confirm it fails for the right reason. A gate that cannot run has failed. Together they cover build, lint, tests, real browser runs against the test server, a search for mocks and skips, and cold reads.

## Step 5: handoff files

**`IMPLEMENT.md`**, the coding agent's prompt. It must require: one work package at a time, in order; run its gate; paste real output into `tracker.md`; one commit per package; never edit the plan or gates; never weaken a test; if the plan is wrong or unclear, write it in `questions.md` and stop that package; stop at review checkpoints.

**`REVIEW.md`**, your own protocol for a fresh session. Trust nothing in the tracker. Diff the plan and gates against the approved commit. Rerun every gate. Compare each commit with its package's file list. Walk the whole UAT and cold-read every step. Check every matrix row. Search for mocks, hardcoded results, skipped tests and parity leftovers. Give a verdict per requirement with evidence. Turn failures into new work packages and repeat until all pass. Save reports in `reviews/`.

## Step 6: attack your own plan

Give a fresh subagent only the repo and `design/16-uat-redesign/1214/`. Ask it to list every point where it would have to guess, and every way to pass a gate without doing the work. Fix them all and repeat with a new subagent until it finds none.

**GATE B: stop. I approve the plan.** Then commit `design/16-uat-redesign/1214/` and record the commit hash for the review.

## Where everything goes

\```text
design/16-uat-redesign/1214/
  planner-prompt.md     this file
  audit.md
  coverage-matrix.md
  concepts/
  plan.md               master plan: design, order, traceability
  screens/
  work-packages/
  gates/
  IMPLEMENT.md
  REVIEW.md
  tracker.md
  questions.md
  reviews/
\```

At each gate, report what is unresolved or unverified first, then the decisions you need from me.

## My original words

These show my intent. If anything above misses or contradicts them, ask me.

> the uat the way it delivers can be better, for an engineer that is unfamiliar with the system the wording and the description is as if you were dropped in the middle of a story that you dont know, act 1,2 im used to, they are not clear but i diduced clarity from what i got, however starting from the act 3 and on, the description is lacking, i explecitly asked that the tester should feel extreme intuitivity i want you to redesign the entire uat concept to be better and clear and easy to understand and grasp as butter, for an engineer the uat is the only way to grasp the entire system and know everything and test everything, so it has to be the best as possible, the delivery is full of junk and cards, i appreciate the attempt the way is tried can be improved by folds, make it better, by design the data lab should have its entire capablity working and functionnal in test server, why is it broken and nothing of it works, parity section is irrelavent in the post rust migration we dont have ts code base anymore, please start from scratch run an parallel audit and determine the best way the system could be eplained and tested even a child could look at it and grasp it, i dont care if it was designed as a game or whatever come up with something better new and outof the box

```

the resulting is attached in eaches nameaspace in the archive

# Intents
these are dervided intents that will be presnted to the deep research agent to improve the narritive along with the audit results of the agents
- the description should not be lacking, do not assume that i know something, so everything should described in detail, however that does not mean:
  - description clutter, no description clutter is allowed, be fulfilling while concise 
  - no reptition, everything should be explained, however that does not give permission for repetition 
- do not take actions on behalf of me, if we have to create something, seed some data, or change a fake rail state for example, no quick auto actions in the uat should be there, however you should be guiding me through it while in a non cluttering way explaining concepts
- the concepts should be different, looking through the concepts of 1214 for example i see that they are similar in content and topology, the idea of the concepts in first place is to find a narrative that is actually clear, the problem here is kind of artistic/phylosophical not something of coding and logic, there for finding something new is the idea so maybe it can provide clear, strong and simple narrative
- designing a concept prototype should provide an entire view of  the uat concept not just drop you in given case page, it should provide full view starting from the home page of the uat concept tothe give case and a second given unrelated case sain "next case" (this is important to allow the agent to design the conept for then etnire system not for the described case only)
- the designing concept agent should be designing it around the entire system not for an example case or act
- the implementing/planning agent should be sticking to its instructions as in for example before starting building the plan wait for my decision on the choosen concept
- i want the planner and implementer agents to focus strictly on consciseness while presrerving coverage of the entire project in explaination

# what i want next from planners and implementing agents
- i want the implementing agent to extend the concept work on an new session by providing better concepts in seperate round directory concepts as in "concepts-round-2" while delivering the intents above in full, preferrably 

# what should deep research
i want you to find narrative delivery approaches and suggestions so the planners can provide better concepts, i want for each of the intents above to be researched and how to be delivered, planned, and implemented in a beter way, i want the uat to improve in folds because i know for a fact there is something impressive out there that has our intents


# output
- a full report on all above + uat designing concepts + approaches, narrative delivery research, conciseness while delivering ...etc
- extension prompt for the implmeneting agents so they implement the round 2 of concepts

i expect great things and break through results, not a quick search and slop, i want deeper meaning and something that i can build on, at least the research should take 5 mins