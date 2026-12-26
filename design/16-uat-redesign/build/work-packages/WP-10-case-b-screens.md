# WP-10 — Case B screens, prefilled Data Lab lookup, ready/step verifiers

**Goal:** build the full Case B prep + Steps B0–B4 screens with exact copy, corrections, Data Lab
switch, ready checks and the five Case B verifier cards, including the truthful merchant API vs
UI wording and `reviewer_notes` key-presence handling.

**Requirements / coverage:** R1–R6; C-07, C-31–C-33, C-38, C-52, C-58. **Depends on:** WP-09
(owner checkpoint passed), WP-05 (deployed), WP-03 (accounts).

**Read first:** `screens/04-case-b-prep.md`, `05-case-b-walk.md`, `09-states.md`,
`08-data-lab.md` (find-case-b section), `data/recipes.md` R7, `data/expected-states.md` Case B,
`data/verifiers.md` Case B, `data/steps.md` Case B metadata.

**Create/Change:**
- `uat-studio/catalog/l5/caseB.ts` — exact transcription of `screens/04-case-b-prep.md` and
  `05-case-b-walk.md`: `CASE_B_PREDICTION: Prediction`; viewpoints table; `CASE_B_ACTIONS` length
  5 ids `case-b-0`..`case-b-4` with exact titles, `plate` (`null` for B0, then `Red confidential
  room`, `Role badge lock`, `One-way mirror`, `Marker on the payment`), six facts, two authored
  folds per step (B0 folds are authored in screens/05), `obstacles` exact and in order from each
  step's own `**Obstacles for this action:**` list in screens/05 (all 7 bullets verbatim
  distributed across the steps per that authored source; steps with `none.` get `obstacles: []`)
  and verifier ids (`case-b-0` `verifierIds: []`;
  prep card is `case-b-lookup` only; B1 card renders `case-b-reviewer-list` and
  `case-b-reviewer-detail`; B2 `case-b-operator-denied`; B3
  `case-b-merchant-row`; B4 `case-b-same-record`); `Data Lab` tab text referencing
  `/data-lab/actions/find-case-b` (read-only lookup). There is **no** `case-b-owner-ready` id.
  Exact required strings include `Governance → AML Cases`, `reviewer_notes`, `Created`,
  `substatus`, `AML_HOLD`, `The merchant screen displays only Created; it does not render
  AML_HOLD anywhere.` and the B0 fallback account; never include the retired `AML & Compliance`
  string.
- `uat-studio/catalog/l5/index.ts`: populate `CASE_B_ACTIONS` and `PREDICTIONS.caseB`; append the
  six Case B screen metadata entries (`/case-b`, `/case-b/0`..`/case-b/4`) to `SCREENS` with the
  exact titles/wallCaptions/nextPath from `data/steps.md`; `getCatalogSummary()` then returns
  `screens: 42, steps: 18, areas: 18, actions: 3, verifiers: 40`. Do not rename existing exports.
- `uat-studio/web/src/views/caseB.ts` and router entries — routes `/case-b`, `/case-b/0`…`/case-b/4`;
  direct links work on reload; the Case B prediction card root carries `data-prediction` and
  renders `CASE_B_PREDICTION` radios + `Show answer` (answer hidden until clicked). `/case-b`
  prep renders the two `<button type="button" aria-pressed>` switch controls `By hand` and
  `Data Lab (quick)` exactly as screens/04 and the shared markup in screens/00 (never radio
  inputs/select/form); `/case-b/0`…`/case-b/4` render no switch. Every Case B verify card root
  carries `[data-verify-card]` + `data-check-id="<checkId>"` (never inside `<form>`) and renders
  labelled `<input type="text">` inputs for its allowed params: `Case id` on every `caseId?` card
  (B1 `case-b-reviewer-list` and `case-b-reviewer-detail`, B2 `case-b-operator-denied`, B3
  `case-b-merchant-row`, B4 `case-b-same-record`) and `Reference` on B3 in addition; labels via
  `<label>`/`aria-label` (shared labels in screens/00), never placeholder-only. The `/case-b`
  `case-b-lookup` card has no params and no inputs. Each `caseId?` card also renders the shared
  `Use last lookup` button (always present; disabled with the `disabled` attribute until a
  `find-case-b`/lookup result exists in memory). Clicking it fills that card's Case id (and B3's
  Reference from `subjectReference` when present) from the in-memory lookup result only (never
  localStorage/logs) and sends no network request; it never calls a verifier. `Check now` always
  calls the server, including with empty inputs. Step B0 has **no verifier card** and explains
  the optional fallback account; B1 has reviewer list + detail cards; B2 operator card; B3
  merchant row card; B4 same-record card. The `find-case-b` result card renders `allowedRole`
  array `["COMPLIANCE","MLRO"]` as `COMPLIANCE or MLRO` and includes the `accounts` line as
  authored in `screens/08`.
- `uat-studio/web/src/views/dataLab.ts` — when `find-case-b` result exists in memory, show a
  non-secret `Case B identifiers found` reminder on `/case-b` only (caseRef, subjectReference,
  merchantEmail); no confidential fields. If the user reloads, they press Run again (read-only).
- Ensure Home `Then Case B — the confidential file` link and wall/nav links point `/case-b`.
- Tests extend `uat-studio/test/l5-catalog.test.ts` (and a small view/static test): Case B has 5 steps + prep; exact required
  strings present (`Governance → AML Cases`, `reviewer_notes`, `Created`, `substatus`, `AML_HOLD`,
  `The merchant screen displays only Created; it does not render AML_HOLD anywhere.`, B0 fallback);
  no banned `AML & Compliance` string; all referenced verifier ids exist in `VERIFIER_IDS`; B0 has
  no verifier and no verifier card; `SCREENS` has 42 rows with exact metadata; every `caseId?`
  card renders `[data-verify-card]`, labelled `Case id` text input and `Use last lookup` button
  (disabled without lookup), and `/case-b` renders the two button switches while B0–B4 do not.
**Must NOT touch:** product code, verifiers logic (already in WP-04), `build/**`, Data Lab
action outputs.
**Gate commands / expected:**
```bash
cd /home/salem/payment-gateway-monolith/uat-studio && bun run build && bun run typecheck && bun test
cd /home/salem/payment-gateway-monolith
# Rebuild + deploy the UAT bundle and confirm core fixes are deployed via local update:
./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose
bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh      # case-b-* PASS on live after WP-05
bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh # PASS after WP-09/10 (all catalog exports + 42 screens)
```
**Browser steps:** `/case-b` prediction; B0 fallback/forgot flow visible; open B1–B4 directly and
reload (standalone); with reviewer account confirm search `AML-00021565` returns 1 row and Review
opens drawer; B2 copy shows no Governance/AML; B3 shows API vs UI note; verifier cards PASS;
`/data-lab/actions/find-case-b` Run returns only non-confidential keys and prefills comparison.
**Evidence:** gate outputs, DOM/screenshot notes for B1–B3, live verifier JSON.
**Stop and ask:** if live labels differ from `screens/04`/`05` (record exact live text and stop
that label; do not invent a replacement without owner).
