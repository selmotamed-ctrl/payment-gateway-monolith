# WP-08 — Product fix: a SUBMIT timeout records UNKNOWN even when the poll worker races

**Goal:** remove the poll race that turns a timed-out confirm into a `VERIFYING` attempt with no
`canonicalError`. After this fix Case A Action 2 reliably returns and persists `UNKNOWN` with
`canonicalError` while keeping the existing poll/inquiry safety.

**Requirements / coverage:** R3, R6; C-14, C-16, C-57; owner Gate A note “Confirm timeout can show
attempt UNKNOWN or VERIFYING (poller race during the 20 s call) … If Phase 4 fixes the poll race,
document it; otherwise teach both honestly.”
**Depends on:** nothing for source; deploy core together with WP-05..WP-07 in the local update.

**Read first:** `backend-rs/crates/pg-flow-engine/src/engine.rs:900-1100,1900-1975`;
`backend-rs/crates/pg-flow-engine/src/error.rs`;
`backend-rs/crates/pg-workers/src/poll.rs:100-140,340-420`;
`backend-rs/crates/pg-domain-flow/src/transition.rs:70-100`;
`backend-rs/crates/pg-flow-engine/src/lib.rs` (`AttemptPatch`, `RailResult::persisted`, `to_result`).

**Change (final, single implementation):**
1. `pg-domain-flow/src/transition.rs` already allows `(Verifying, Unknown)` at lines 83-90 — do
   **not** change the transition table. Add unit test
   `verifying_can_become_unknown_on_ambiguous_submit` asserting `is_allowed(PaymentStatus::Verifying, PaymentStatus::Unknown)`.
2. In `backend-rs/crates/pg-flow-engine/src/engine.rs` `run_confirm`, replace the
   `PaymentStatus::Unknown` arm at lines 965-973 with exactly:
   ```rust
   PaymentStatus::Unknown => {
       let patch = with_phase_outputs(execution_error_patch(&execution), &execution);
       match self
           .transition(&mut current, PaymentStatus::Unknown, patch.clone())
           .await
       {
           Ok(()) => {}
           Err(error) if error.code == codes::ATTEMPT_STATE_CONFLICT => {
               let mut fresh = self.get_attempt(&current.id).await?;
               match fresh.status {
                   PaymentStatus::Unknown
                   | PaymentStatus::Succeeded
                   | PaymentStatus::Failed
                   | PaymentStatus::Expired
                   | PaymentStatus::Cancelled
                   | PaymentStatus::Blocked => {
                       // Another writer already recorded an unresolved or terminal outcome.
                       return Ok(RailResult::persisted(fresh));
                   }
                   PaymentStatus::Verifying | PaymentStatus::Authorizing => {
                       // A poll inquiry moved the attempt while SUBMIT timed out. The ambiguous
                       // SUBMIT still owns the outcome: record UNKNOWN with canonical_error.
                       match self
                           .transition(&mut fresh, PaymentStatus::Unknown, patch)
                           .await
                       {
                           Ok(()) => return Ok(self.to_result(&fresh, &execution)),
                           Err(error) if error.code == codes::ATTEMPT_STATE_CONFLICT => {
                               let latest = self.get_attempt(&current.id).await?;
                               return Ok(RailResult::persisted(latest));
                           }
                           Err(error) => return Err(error),
                       }
                   }
                   _ => return Ok(RailResult::persisted(fresh)),
               }
           }
           Err(error) => return Err(error),
       }
       return Ok(self.to_result(&current, &execution));
   }
   ```
   This is the only implementation: existing Succeeded short-circuit at the top of `run_confirm`
   and `on_state_conflict` for other callers stay unchanged; no separate "adjust" note.
3. Add deterministic engine test in `pg-flow-engine/src/engine.rs` tests (existing in-memory
   `FlowStore` fake):
   `submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying`.
   **Verified product behavior (do not confuse the two error paths):** an `EgressError::timeout()`
   transport failure reaches `step.rs::failed_result` and sets `canonical_error =
   Some("Gateway request timed out")` (the existing `otp_timeout_is_unknown_and_never_retried_or_resubmitted`
   test asserts that and must keep passing). The live Fake Rails `timeout_on_confirm` preset does
   **not** raise an egress timeout: it sleeps ~20 s then returns an HTTP **504** JSON
   `{"error":"gateway_timeout","message":"Upstream switch did not respond"}`. For Edfali's SUBMIT
   step (`required` outputs `status` and `provider_reference`), `step.rs::finish_http` sees no
   required output in that 504 body and builds exactly
   `MISSING_REQUIRED_OUTPUT: status, provider_reference` (and status `UNKNOWN` because
   `side_effect = MOVES_MONEY`). So the new unit test must model the **HTTP 504 / missing required
   output** path, not `EgressError::timeout()`.
   Implement the test with dedicated fakes in `engine.rs` tests (no product behavior change):
   - Add a SUBMIT fixture flow (either extend `TestFlow` with a `submit` flag or add a local
     `SubmitTimeoutFlow`) whose `FlowPhase::Submit` returns one step:
     `FlowStep::json("submit", HttpMethod::Post, "https://api.example/submit").side_effect(SideEffect::MovesMoney).retry_policy(RetryPolicy::Never).outputs(vec![StepOutput::new("status", Some("status"), OutputStore::State, true), StepOutput::new("provider_reference", Some("provider_reference"), OutputStore::ProviderRef, true)])`
     (outputs in that exact order; use the existing `FlowPhase::Submit` arm pattern).
   - Add an egress fake (either a local `TimeoutSubmitEgress` or extend `TestEgress` with a
     response override) whose `send` returns `Ok(EgressResponse { status: 504, headers: empty
     BTreeMap, raw_text: "{\"error\":\"gateway_timeout\",\"message\":\"Upstream switch did not
     respond\"}".to_owned(), data: json!({"error":"gateway_timeout","message":"Upstream switch did
     not respond"}), url: request.url })` and counts requests. Do not return
     `Err(EgressError::timeout())`.
   - Add a store fake wrapper `PollRaceStore` implementing `FlowStore` (same methods as
     `TestStore`): start `Attempt::new("a1", "REF-1", dec("125.0000"), "LYD")` with
     `status = PaymentStatus::AwaitingCustomer`; hold `race_pending: Mutex<bool> = true`. In
     `update_attempt`, if `patch.status == Some(PaymentStatus::Unknown)` and `race_pending` is
     true: take/clear `race_pending`, mutate the stored row to `status =
     PaymentStatus::Verifying`, `canonical_error = None`, `substatus = None`, and return
     `Err(StoreError::StateConflict { expected: patch.expected_status.map(...).unwrap_or_default(),
     observed: "VERIFYING".to_owned() })` (the `From<StoreError>` mapping yields
     `ATTEMPT_STATE_CONFLICT`; `TestStore`'s `update_attempt_in_place` default delegates here, so
     implement `update_attempt` and let the default assign `*attempt` on success). Every other
     call (including the AwaitingCustomer→Authorizing transition and the second Unknown write)
     uses the normal expected-status check + `patch.apply`. `load_attempt` returns the stored row.
   - Call `engine.confirm("a1", &Map::new(), ConfirmOptions::default())` (or `claimed(None)`; with
     `default()` the first `AwaitingCustomer → Authorizing` write exercises the normal path). The
     first `transition(current, Unknown, patch)` must hit the race, return
     `ATTEMPT_STATE_CONFLICT`, load the fresh `VERIFYING` row, and the new `run_confirm` arm must
     transition `VERIFYING → UNKNOWN` with the same patch (the second transition succeeds because
     the continue-condition `PaymentStatus::Verifying | PaymentStatus::Authorizing` matches and
     the allow-list already permits `(Verifying, Unknown)`).
   Assert:
   - `confirm` returns `RailResult.status == PaymentStatus::Unknown`;
   - `canonical_error == Some("MISSING_REQUIRED_OUTPUT: status, provider_reference")`;
   - a fresh `get_attempt`/`load_attempt` is `UNKNOWN` with that same `canonical_error`;
   - `PollRaceStore` saw exactly two `Unknown` transition attempts (first conflicted, second
     succeeded) and the SUBMIT egress fake's request count is exactly 1 (no retry of the money
     step);
   - existing timeout tests continue to expect `"Gateway request timed out"` for
     `EgressError::timeout()`.
   Keep the existing timeout test passing.
4. No change to poll worker schedule; a poll may later move `UNKNOWN` → `VERIFYING` on a real
   inquiry. The `case-a-timeout` verifier still returns `FAILED` with the exact poll-race reason
   if a pre-fix `VERIFYING` attempt is observed. `screens/03-case-a-walk.md` keeps the fallback
   note honestly.
**Must NOT touch:** money-step retry rules (NEVER), finalize, ledger, checkout HTTP contract,
error codes beyond this arm, `build/**`.
**Gate commands / expected:**
```bash
cd /home/salem/payment-gateway-monolith/backend-rs
cargo fmt --all --check
cargo clippy -p pg-domain-flow -p pg-flow-engine --all-targets -- -D warnings
cargo test -p pg-domain-flow --lib transition
cargo test -p pg-flow-engine --lib submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying
cd /home/salem/payment-gateway-monolith
./deploy/deploy.sh deploy/deploy.local.env --update --only=core --yes --verbose
bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh   # full gate-05 now passes (all WP-05..08 fixes deployed)
bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh  # after WP-17: live Case A Actions 1–7 + timeout verifier PASS
```
**Browser steps:** after deploying core with WP-05..07 and WP-17, run Case A Action 1 (fresh Sandbox link)
then Action 2 (confirm). Expected: confirm returns HTTP 200 `status:"UNKNOWN"` with
`canonicalError` starting `MISSING_REQUIRED_OUTPUT`; the attempt mirror shows `UNKNOWN` with the
same error, and pressing `Check now` on Action 2 (`case-a-timeout`) passes. Pre-fix `VERIFYING`
remains documented in `screens/03-case-a-walk.md` as fallback only.
**Evidence:** test outputs; live Case A verify JSON (`case-a-timeout` PASS); live confirm response
(redacted).
**Stop and ask:** if any existing test asserts `(Verifying, Unknown)` is illegal (record exact
test and stop; do not weaken it without owner decision) or if the live confirm returns a status
other than UNKNOWN/SUCCEEDED after the fix.
