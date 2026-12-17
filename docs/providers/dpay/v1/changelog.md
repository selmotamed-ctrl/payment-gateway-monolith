<!-- GENERATED FILE. Source: provider-contracts/dpay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Changelog — DPay

Released provider contract versions are immutable. A breaking change requires a new contract version; additive changes are recorded here and in the manifest.

## v1 — 2026-12-17

- **Status:** released
- **Breaking:** No
- **Summary:** Initial versioned provider contract for DPay (دي باي) generated from descriptor dpay/dpay.

- Declared 4 collection mode(s): OTP_PULL, REDIRECT, EMBEDDED, HYBRID.
- Declared all 12 lifecycle operations (credential check, pre-initiate, initiate, submit, verify, cancel, void, capture, full/partial refund, reversal, settlement).
- Declared API_KEY authentication profile and credential rotation controls.
- Declared 6 webhook events with HMAC_SHA256 signing (TIMESTAMP_DOT_RAW_BODY).
- Declared amount/currency profile, FSM/wire status ties, hosted/SDK surfaces, test personas, scenarios, magic inputs, examples and reconciliation statement contract.
