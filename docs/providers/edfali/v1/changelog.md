<!-- GENERATED FILE. Source: provider-contracts/edfali/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Changelog — Edfali

Released provider contract versions are immutable. A breaking change requires a new contract version; additive changes are recorded here and in the manifest.

## v1 — 2026-12-17

- **Status:** released
- **Breaking:** No
- **Summary:** Initial versioned provider contract for Edfali (إدفالي) generated from descriptor edfali/edfali and blueprint edfali-sadad-otp.

- Declared 1 collection mode(s): OTP_PULL.
- Declared all 12 lifecycle operations (credential check, pre-initiate, initiate, submit, verify, cancel, void, capture, full/partial refund, reversal, settlement).
- Declared API_KEY authentication profile and credential rotation controls.
- Declared 6 webhook events with HMAC_SHA256 signing (SORTED_VALUES_HASH).
- Declared amount/currency profile, FSM/wire status ties, hosted/SDK surfaces, test personas, scenarios, magic inputs, examples and reconciliation statement contract.
