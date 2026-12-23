# L2 — Break the promise

## The idea in a child's words

A payment gateway makes big promises: *never charge twice*, *never guess when the bank goes quiet*, *never let the wrong person look*, *never lose the books*. You are the tester. First you say how you think a careless, simple version of the system would break a promise — that is only a guess written on a slip of paper; we never build or run the careless version. Then you do the real attack on the real system yourself: make the bank hang, press pay again, sign in as the wrong person, ask a report to write. Nobody in the UAT attacks for you. After each attack, three witnesses tell you what the defenders recorded: **Record** (the rows and books), **Alert** (a case or alarm sent to a human), **Log** (the audit, step and wire trail). If the harm stays at zero and the witnesses agree, the promise held. If a witness is missing or the promise broke, you found a real defect and must say exactly where.

Lane rules: unit of learning = a harm that must not happen; mental work = guess how a naive design fails, then attack the real one; **must** = do one calm normal payment first and show what defenders see (logs, alerts, records); **never** = present the naive design as running code.

## Ten possible forms for the main teaching object

| # | Form of the main teaching object | Likelihood a typical AI suggests it | What makes it a distinct form |
|---|---|---|---|
| 1 | Promise card beside an attack checklist | High | A card states the promise; the tester ticks attacks from a list. |
| 2 | Red-team dossier / incident case file | High | Each harm is a closed case file with evidence photos and a verdict. |
| 3 | Naive-vs-real split screen | High | Two panes compare a cartoon "bad design" with real behaviour. |
| 4 | Comic-strip near-miss | High | Panels tell a little story of a customer nearly harmed. |
| 5 | Evidence log table | Medium-High | Rows of attacks, expected log lines and records. |
| 6 | Flight-recorder strip | Medium | A black box prints traces while the tester shakes the system. |
| 7 | Tamper-evident wax seal on an envelope | Low | The promise is a seal; the tester tries to tamper without leaving a mark. |
| 8 | Seismograph drum under the promise | Low | Each attack is a shake; three pens trace Record, Alert and Log. |
| 9 | Three-witness courtroom | Low-Medium | A rumour (the naive guess) is cross-examined by Record, Alert and Log. |
| 10 | **The Break Bench** — a promise bar clamped on a stress rig, one attack lever, a torn paper guess slip, and three witness gauges | Low (chosen) | The tester predicts on paper, pulls one real attack, and reads what defenders actually left behind. |

## Chosen form: The Break Bench

I chose the unlikely physical stress rig (#10) because it teaches the lane's thinking instead of decorating it:

1. **Guess before act is built into the object.** The torn "guess slip" sits beside the lever and must be thought about before the attack. It is explicitly paper, not software: *a guess is not code; nothing runs from it.* The naive design can therefore be talked about honestly without ever pretending it exists.
2. **What defenders see has three named seats.** Record, Alert and Log are fixed dials on every bench page. That makes "show what defenders see" unavoidable and comparable across all 18 areas. When no alert is right, the bench says *why* the alert dial is quiet instead of inventing one.
3. **The tester is always the attacker.** Every page has one real action on the real apps (open the wrong role, repeat the exact confirm, ask a provisional schema to file); the UAT only guides and reads real state.
4. **Verdict is read, not ticked.** "Promise held" means the harm did not happen and the witness dials match; a missing or contradictory dial is an open defect.

## Main risk

The bench can become a vocabulary tax or a ritual. If every step forces the words "pull the lever" and three fake gauges, testers stop noticing the real differences between areas. Mitigations: on-screen labels stay plain (**Promise**, **Harm**, **Your guess**, **Do the attack**, **Record / Alert / Log**, **Verdict**); the metaphor appears only in the short introduction; "No alert expected — and here is why" is a first-class answer; and each area varies the kind of attack (wrong role, replay, malformed request, wrong plane, bad file, cheap spec, wrong certificate). A second risk: testers treat the guess slip as a demo and expect it to run. It is labelled *Not code, not running — just your prediction* and is never graded.

## What this concept handles badly

- **Calm and setup content.** A normal payment and account setup contain no harm to attack. The bench handles this by making one calm payment the mandatory "baseline pull" before any attack, but it will always feel like a prelude rather than the game.
- **Areas with no attacker seat in a browser.** Boot fences, deploy, backups behind mTLS, and external DR labs cannot be attacked by a tester from a browser. The bench must switch to read-only evidence or a sealed "cannot attack here — NOT VERIFIED" plate, which weakens the act-first feel.
- **Teaching and support content.** Guide, Academy, Companion and UAT tooling have weak harms ("could teach a wrong step", "could accept a revoked certificate"). The attack becomes a verification errand rather than a red-team move.
- **Preventive-only refusals.** Some attacks end at the front door with a 403 or 400 and leave no record, alert, or log change. Two of the three dials stay quiet; this concept risks making honest silence look like a missing witness.
- **Heavy confidential preparation.** Case B needs three identities (authorised reviewer, wrong-role operator, merchant owner). Account preparation outweighs the attack itself.
