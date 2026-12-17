<!-- GENERATED FILE. Source: provider-contracts/cbl_lypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Changelog — CBL LYPay

Released provider contract versions are immutable. A breaking change requires a new contract version; additive changes are recorded here and in the manifest.

## v1 — 2026-12-17

- **Status:** released
- **Breaking:** No
- **Summary:** Initial versioned provider contract for CBL LYPay (لاي باي) generated from descriptor cbl_lypay/ly_pay and blueprint cbl-lypay.

- Declared 2 collection mode(s): PUSH_APPROVAL, QR_DISPLAY.
- Declared all 12 lifecycle operations (credential check, pre-initiate, initiate, submit, verify, cancel, void, capture, full/partial refund, reversal, settlement).
- Declared TOKEN_ENDPOINT authentication profile and credential rotation controls.
- Declared 6 webhook events with HMAC_SHA256 signing (TIMESTAMP_DOT_RAW_BODY).
- Declared amount/currency profile, FSM/wire status ties, hosted/SDK surfaces, test personas, scenarios, magic inputs, examples and reconciliation statement contract.
