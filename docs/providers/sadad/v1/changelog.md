<!-- GENERATED FILE. Source: provider-contracts/sadad/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Changelog — Sadad

Released provider contract versions are immutable. A breaking change requires a new contract version; additive changes are recorded here and in the manifest.

## v1 — 2026-12-17

- **Status:** released
- **Breaking:** No
- **Summary:** Initial versioned provider contract for Sadad (سداد) generated from descriptor sadad/sadad and blueprint edfali-sadad-otp.

- Declared 1 collection mode(s): OTP_PULL.
- Declared all 12 lifecycle operations (credential check, pre-initiate, initiate, submit, verify, cancel, void, capture, full/partial refund, reversal, settlement).
- Declared PERMANENT_TOKEN authentication profile and credential rotation controls.
- Declared 6 webhook events with HMAC_SHA256 signing (SORTED_KEY_VALUE_AMP).
- Declared amount/currency profile, FSM/wire status ties, hosted/SDK surfaces, test personas, scenarios, magic inputs, examples and reconciliation statement contract.
