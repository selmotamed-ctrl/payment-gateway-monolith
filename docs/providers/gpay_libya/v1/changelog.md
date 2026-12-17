<!-- GENERATED FILE. Source: provider-contracts/gpay_libya/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Changelog — GPay Libya

Released provider contract versions are immutable. A breaking change requires a new contract version; additive changes are recorded here and in the manifest.

## v1 — 2026-12-17

- **Status:** released
- **Breaking:** No
- **Summary:** Initial versioned provider contract for GPay Libya (جي باي ليبيا) generated from descriptor gpay_libya/gpay_libya.

- Declared 5 collection mode(s): OTP_PULL, PUSH_APPROVAL, QR_DISPLAY, DEEP_LINK, HYBRID.
- Declared all 12 lifecycle operations (credential check, pre-initiate, initiate, submit, verify, cancel, void, capture, full/partial refund, reversal, settlement).
- Declared REQUEST_SIGNATURE authentication profile and credential rotation controls.
- Declared 6 webhook events with HMAC_SHA256 signing (SORTED_KEY_VALUE_AMP).
- Declared amount/currency profile, FSM/wire status ties, hosted/SDK surfaces, test personas, scenarios, magic inputs, examples and reconciliation statement contract.
