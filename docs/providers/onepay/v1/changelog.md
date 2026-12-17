<!-- GENERATED FILE. Source: provider-contracts/onepay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Changelog — OnePay

Released provider contract versions are immutable. A breaking change requires a new contract version; additive changes are recorded here and in the manifest.

## v1 — 2026-12-17

- **Status:** released
- **Breaking:** No
- **Summary:** Initial versioned provider contract for OnePay (ون باي) generated from descriptor onepay/onepay and blueprint hybrid-wallet-rails.

- Declared 4 collection mode(s): OTP_PULL, QR_DISPLAY, PAY_CODE, HYBRID.
- Declared all 12 lifecycle operations (credential check, pre-initiate, initiate, submit, verify, cancel, void, capture, full/partial refund, reversal, settlement).
- Declared MUTUAL_TLS authentication profile and credential rotation controls.
- Declared 6 webhook events with HMAC_SHA256 signing (TIMESTAMP_DOT_RAW_BODY).
- Declared amount/currency profile, FSM/wire status ties, hosted/SDK surfaces, test personas, scenarios, magic inputs, examples and reconciliation statement contract.
