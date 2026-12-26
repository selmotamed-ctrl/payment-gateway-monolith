# Teach-back questions (Phase 0) — NOT FOR LANE AUTHORS

Fresh-reader questions written before the concepts exist. Answers are the truth the reader must reach in their own words. Do not open this file while authoring Phase 1/2.

## Case A — bank silence, UNKNOWN, resolve, repeat

1. **Q:** A payment's confirm call times out after the bank may already have taken the money. What status does the gateway record, and why are "failed" and "succeeded" both wrong at that moment?
   **A:** It records `UNKNOWN`. "Succeeded" is wrong because we have no verified bank confirmation; "failed" is wrong because the bank may have captured the money and we could lose/duplicate money. `UNKNOWN` means we must ask the bank or a person to find the truth.

2. **Q:** How does the payment go from `UNKNOWN` to `SUCCEEDED` in Case A, and which system is trusted to say so?
   **A:** After the bank approves the held transaction (Fake Rails `APPROVE` → `PAID`), a status inquiry (payer return/status page `Check status now` or `/api/v1/return/<token>`, or a staff inquire on Live) runs the VERIFY flow and trusts the provider's verified status; the attempt becomes `SUCCEEDED` and one balanced journal entry is posted.

3. **Q:** When the tester repeats the exact same confirm request after the payment succeeded, what must stay the same and what proves no double charge?
   **A:** The same idempotency key returns the original `SUCCEEDED` result; the link still has one attempt for that intent, one journal entry, five journal lines, debits = credits = `126.5000 LYD`; no second charge.

4. **Q:** What command / screen evidence shows "nobody paid yet" while the attempt is UNKNOWN?
   **A:** The attempt row shows `status = UNKNOWN` with `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`; the Fake Rails transaction is still `AWAITING_ACTION`/held; there are zero journal entries for the attempt; checkout `GET /logs/<attemptId>` returns `UNKNOWN`.

5. **Q:** Name the two preparation ways for Case A and the single "you are ready" check they share.
   **A:** By hand: seed Sandbox workspace in Admin → Sandbox Overview, copy the 125.0000 LYD link, apply Fake Rails `timeout_on_confirm` to Edfali on the Fake Rails portal Scenarios & chaos page (or control API). Data Lab: one action seeds workspace/link and applies the preset. Shared check: opening the `sbx_` link shows the merchant name, 125.0000 LYD, test-mode badge and Edfali as a visible rail.

6. **Q:** What could make UNKNOWN never resolve even after the tester clicks Check status now, and what should they check?
   **A:** The bank transaction is still pending/not approved (Fake Rails transaction must be `PAID`), the inquiry is in its cooldown window, or the Fake Rails scenario was restored but the tx wasn't approved. Also the browser may land on dead `localhost:5103` because of the return-redirect bug; use `:8083/pay/status?attempt_token=...&reference=...`.

## Case B — confidential AML data hidden from wrong role and person concerned

1. **Q:** Which roles/authorities may read confidential AML cases, and which test account is the "wrong role" and why?
   **A:** Only COMPLIANCE/MLRO (or `aml:read`, `aml:write`, `aml.read_confidential`, `*`) may read. `uat.operator@pg.dev` (OPERATOR) is the wrong role: its authorities are attempt/case/merchant/KYB/report_engine:run only, with no AML authority.

2. **Q:** What three independent refusals happen when the OPERATOR account tries to see the case?
   **A:** (1) The Admin sidebar does not show the AML & Compliance section; (2) direct `/aml/cases` URL redirects to `/dashboard`; (3) APIs return HTTP 403 `EDGE_AUTHORITY_DENIED` with required `COMPLIANCE|MLRO|aml:read|aml:write` (and operator-cases detail returns 404, not the AML case).

3. **Q:** What can the merchant that owns the held payment see, and what stays hidden?
   **A:** The merchant sees its own payment row with status/substatus `AML_HOLD` and normal payment fields only (reference, amounts, customer masked, etc.). The confidential case id/ref, trigger reason, severity inputs, reviewer notes, confidential flag and evidence are absent; merchant/admin AML endpoints refuse the merchant session (admin edge 401, merchant edge 404), and AML-confidential report templates are excluded from merchant catalog.

4. **Q:** Why is it important that the merchant is not told "you are under AML investigation", and what is the name of the rule that prevents this?
   **A:** Tipping off a suspect is illegal/risky; the **tipping-off guard** blocks AML confidentiality markers/messages from reaching merchants/customers and suppresses confidential AML notification content. The merchant only sees a neutral hold/substatus needed to operate.

5. **Q:** Where in the product does an authorized reviewer see the case, and what known blocker exists today?
   **A:** Admin portal → AML & Compliance → AML Cases (`/aml/cases`) with the `AML-CONFIDENTIAL` banner, queue row (subject, severity, status, rule, amount, SLA, reviewer, Review action); opening the drawer is currently blocked by a 500 decoding `journal_entries.ref_type` as text (`admin_aml.rs:1204` missing `::text`) — fix required; list endpoint already shows the confidential row.

6. **Q:** What are the two preparation ways for Case B and the shared "you are ready" check?
   **A:** By hand: sign in as dev-admin (COMPLIANCE) to find `AML-00021565` in AML Cases; sign in separately as `uat.operator@pg.dev` (no AML menu, redirect, 403); sign in as the owning merchant owner (MFA email code via Maildev) and see its payment shows `AML_HOLD` with no case data. Data Lab: read-only action finds a real confidential case + owning merchant + non-AML operator account and pre-fills/verifies the three responses. Shared check: authorized list returns a confidential row, operator request gets 403, merchant payment row has `AML_HOLD` and no confidential keys.
