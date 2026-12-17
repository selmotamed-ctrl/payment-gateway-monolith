<!-- GENERATED FILE. Source: provider-contracts/mypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Changelog — MyPay

Released provider contract versions are immutable. A breaking change requires a new contract version; additive changes are recorded here and in the manifest.

## v1 — 2026-12-17

- **Status:** released
- **Breaking:** No
- **Summary:** Initial versioned provider contract for MyPay (ماي باي) generated from descriptor mypay/mypay and blueprint mypay-tlync-redirect.

- Declared 1 collection mode(s): REDIRECT.
- Declared all 12 lifecycle operations (credential check, pre-initiate, initiate, submit, verify, cancel, void, capture, full/partial refund, reversal, settlement).
- Declared TOKEN_ENDPOINT authentication profile and credential rotation controls.
- Declared 6 webhook events with HMAC_SHA256 signing (RAW_BODY).
- Declared amount/currency profile, FSM/wire status ties, hosted/SDK surfaces, test personas, scenarios, magic inputs, examples and reconciliation statement contract.
