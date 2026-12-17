<!-- GENERATED FILE. Source: provider-contracts/neompay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Changelog — NeomPay

Released provider contract versions are immutable. A breaking change requires a new contract version; additive changes are recorded here and in the manifest.

## v1 — 2026-12-17

- **Status:** released
- **Breaking:** No
- **Summary:** Initial versioned provider contract for NeomPay (نيوم باي) generated from descriptor neompay/neompay and blueprint neompay-internal.

- Declared 4 collection mode(s): OTP_PULL, PUSH_APPROVAL, QR_DISPLAY, HYBRID.
- Declared all 12 lifecycle operations (credential check, pre-initiate, initiate, submit, verify, cancel, void, capture, full/partial refund, reversal, settlement).
- Declared MUTUAL_TLS authentication profile and credential rotation controls.
- Declared 6 webhook events with HMAC_SHA256 signing (SORTED_KEY_VALUE_AMP).
- Declared amount/currency profile, FSM/wire status ties, hosted/SDK surfaces, test personas, scenarios, magic inputs, examples and reconciliation statement contract.
