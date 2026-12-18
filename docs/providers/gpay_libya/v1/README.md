<!-- GENERATED FILE. Source: provider-contracts/gpay_libya/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# GPay Libya — Provider Contract (gpay_libya · v1)

**العنوان:** جي باي ليبيا — عقد المزوّد `gpay_libya` الإصدار `v1`.

> GPay Libya emulated provider contract covering OTP_PULL, PUSH_APPROVAL, QR_DISPLAY, DEEP_LINK, HYBRID collection modes, gpay_libya auth, lifecycle, webhooks and settlement.

This package is the versioned provider contract for **GPay Libya** (جي باي ليبيا). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is [provider-contracts/gpay_libya/v1/manifest.json](../../../../provider-contracts/gpay_libya/v1/manifest.json).

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | `gpay_libya` |
| Provider family | `gpay_libya` |
| Contract version | `v1` (schema `1.0`) |
| Display name (EN) | GPay Libya |
| Display name (AR) | جي باي ليبيا |
| Operator | GPay Libya |
| Kind / country | DIRECT / LY |
| Status | supported |
| Runtime descriptor rail / gateway | `gpay_libya` / `gpay_libya` |
| Aliases | `gpay`, `gpay_libya` |
| Legacy emulator base path | `/rails/gpay_libya` |
| Versioned provider base path | `/providers/gpay_libya/v1` |
| Blueprint keys | — (descriptor-only family) |
| Blueprint rail code | — |
| Collection modes | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK`, `HYBRID` |

### Collection modes

| Mode | Meaning | Customer action |
| :--- | :--- | :--- |
| `PUSH_APPROVAL` | Provider sends a push notification/wallet approval request to the payer's device. | Tap approve/decline in the wallet app (simulated in the tester portal). |
| `QR_DISPLAY` | Checkout shows an EMVCo-style QR payload for the payer's bank/wallet app. | Scan the QR code with a wallet/bank app. |
| `OTP_PULL` | Provider sends an SMS OTP; the payer enters it on the checkout page. | Read the OTP on the registered phone and submit it. |
| `DEEP_LINK` | Checkout exposes a wallet deep link that opens the provider app with the payment prefilled. | Tap the deep link to open the wallet app. |
| `HYBRID` | One provider supports several concrete methods; the payer picks the sub-mode. | Choose OTP, QR, pay-code, push or deep-link method and complete it. |

### Capability flags

| Feature | Supported |
| :--- | :--- |
| partialRefund | Yes |
| fullRefund | Yes |
| void | Yes |
| capture | Yes |
| cancel | Yes |
| reversal | Yes |
| disputeChargeback | Yes |
| webhooks | Yes |
| idempotency | Yes |
| recurring | No |
| hostedCheckout | Yes |
| embeddedWidget | No |
| qr | Yes |
| payCode | No |
| deepLink | Yes |
| pushApproval | Yes |
| sdk | No |
| multipleCurrencies | No |

### Operations

| Operation | Name | Phase | Supported | Mode | Endpoints |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `credential_check` | Credential check | CREDENTIAL_CHECK | Yes | credential_endpoint | `credential_check` |
| `pre_initiate` | Pre-initiate validation | PRE_INITIATE | Yes | validation_endpoint | `pre_initiate` |
| `initiate` | Initiate payment | INITIATE | Yes | provider_endpoint | `initiate` |
| `submit` | Submit / confirm payment | SUBMIT | Yes | confirmation_endpoint | `submit` |
| `verify` | Verify / inquiry | VERIFY | Yes | status_inquiry | `verify` |
| `cancel` | Cancel payment | CANCEL | Yes | cancel_endpoint | `cancel` |
| `void` | Void payment | VOID | Yes | void_endpoint | `void` |
| `capture` | Capture authorized funds | CAPTURE | Yes | explicit_capture_endpoint_with_implicit_on_confirm | `capture` |
| `refund_full` | Full refund | REFUND | Yes | refund_endpoint_full_amount | `refund` |
| `refund_partial` | Partial refund | REFUND | Yes | refund_endpoint_partial_amount | `refund` |
| `reversal` | Reversal / chargeback reversal | REFUND | Yes | reversal_endpoint | `reversal` |
| `settlement` | Settlement statement fetch | SETTLEMENT_FETCH | Yes | statement_fetch | `statement` |

### Endpoints

| Endpoint | Method & path | Phase | Operation | Auth | Content types |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `initiate` | `POST /request` | INITIATE | initiate | request_signature | application/json, multipart/form-data |
| `submit` | `POST /confirm` | SUBMIT | submit | request_signature | application/json, multipart/form-data |
| `verify` | `GET /status/{reference}` | VERIFY | verify | request_signature | application/json |
| `cancel` | `POST /cancel` | CANCEL | cancel | request_signature | application/json, multipart/form-data |
| `credential_check` | `GET /credential/check` | CREDENTIAL_CHECK | credential_check | request_signature | application/json |
| `pre_initiate` | `POST /pre-initiate` | PRE_INITIATE | pre_initiate | request_signature | application/json |
| `void` | `POST /void` | VOID | void | request_signature | application/json |
| `capture` | `POST /capture` | CAPTURE | capture | request_signature | application/json |
| `refund` | `POST /refund` | REFUND | refund_full | request_signature | application/json |
| `reversal` | `POST /reversal` | REFUND | reversal | request_signature | application/json |
| `statement` | `GET /statement` | SETTLEMENT_FETCH | settlement | request_signature | text/csv, application/json, application/vnd.openxmlformats-officedocument.spreadsheetml.sheet |

### Quick facts

| Item | Value |
| :--- | :--- |
| Auth profile(s) | `request_signature` (REQUEST_SIGNATURE) |
| Amount profile | scale `100`, precision `2`, rounding `NEAREST`, wire format `STRING_DECIMAL`, `LYD` |
| Amount range | `1.0000` – `10000.0000` LYD |
| Webhook signing | `HMAC_SHA256` `SORTED_KEY_VALUE_AMP` (`X-Signature`) |
| Webhook events | `payment.paid`, `payment.refunded`, `payment.failed`, `payment.cancelled`, `payment.voided`, `payment.reversed` |
| Statement formats | `csv`, `json`, `xlsx` |
| Test accounts | 5 personas per emulated rail |
| Changelog entries | 1 |

## Documentation map

- [Authentication](authentication.md)
- [Endpoints](endpoints.md)
- [Lifecycle & FSM](lifecycle.md)
- [Webhooks](webhooks.md)
- [Errors](errors.md)
- [Testing & chaos](testing.md)
- [Reconciliation](reconciliation.md)
- [Examples](examples.md)
- [Changelog](changelog.md)
- [OpenAPI 3.1](openapi.json)
- [AsyncAPI 3.0](asyncapi.json)
- [العربية (Arabic)](ar/README.md)

## Generated outputs

All files in this directory are generated from the manifest. Do not edit them by hand.

- Human manual: [Authentication](authentication.md), [Endpoints](endpoints.md), [Lifecycle & FSM](lifecycle.md), [Webhooks](webhooks.md), [Errors](errors.md), [Testing & chaos](testing.md), [Reconciliation](reconciliation.md), [Examples](examples.md), [Changelog](changelog.md), [العربية (Arabic)](ar/README.md)
- Machine-readable: [OpenAPI 3.1](openapi.json), [AsyncAPI 3.0](asyncapi.json)
- Manifest: [manifest.json](../../../../provider-contracts/gpay_libya/v1/manifest.json)

Regenerate with:

```bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
```
