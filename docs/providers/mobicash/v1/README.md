<!-- GENERATED FILE. Source: provider-contracts/mobicash/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# MobiCash — Provider Contract (mobicash · v1)

**العنوان:** موبي كاش — عقد المزوّد `mobicash` الإصدار `v1`.

> HYBRID card, pay-code, and EMVCo QR collection rails.

This package is the versioned provider contract for **MobiCash** (موبي كاش). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is [provider-contracts/mobicash/v1/manifest.json](../../../../provider-contracts/mobicash/v1/manifest.json).

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | `mobicash` |
| Provider family | `mobicash` |
| Contract version | `v1` (schema `1.0`) |
| Display name (EN) | MobiCash |
| Display name (AR) | موبي كاش |
| Operator | Masarat |
| Kind / country | DIRECT / LY |
| Status | supported |
| Runtime descriptor rail / gateway | `mobicash` / `mobicash` |
| Aliases | `mobi cash`, `mobicash` |
| Legacy emulator base path | `/rails/mobicash` |
| Versioned provider base path | `/providers/mobicash/v1` |
| Blueprint keys | `hybrid-wallet-rails` |
| Blueprint rail code | `mobicash` |
| Collection modes | `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE`, `HYBRID` |

### Collection modes

| Mode | Meaning | Customer action |
| :--- | :--- | :--- |
| `OTP_PULL` | Provider sends an SMS OTP; the payer enters it on the checkout page. | Read the OTP on the registered phone and submit it. |
| `QR_DISPLAY` | Checkout shows an EMVCo-style QR payload for the payer's bank/wallet app. | Scan the QR code with a wallet/bank app. |
| `PAY_CODE` | Checkout shows a short numeric pay code for the payer's wallet app or SMS/USSD. | Enter/send the pay code in the wallet app. |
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
| payCode | Yes |
| deepLink | No |
| pushApproval | No |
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
| `initiate` | `POST /payment` | INITIATE | initiate | bearer_token | application/json, multipart/form-data |
| `submit` | `POST /payment/{payment_uuid}/confirm` | SUBMIT | submit | bearer_token | application/json, multipart/form-data |
| `verify` | `GET /status/{reference}` | VERIFY | verify | bearer_token | application/json |
| `credential_check` | `GET /credential/check` | CREDENTIAL_CHECK | credential_check | bearer_token | application/json |
| `pre_initiate` | `POST /pre-initiate` | PRE_INITIATE | pre_initiate | bearer_token | application/json |
| `cancel` | `POST /cancel` | CANCEL | cancel | bearer_token | application/json |
| `void` | `POST /void` | VOID | void | bearer_token | application/json |
| `capture` | `POST /capture` | CAPTURE | capture | bearer_token | application/json |
| `refund` | `POST /refund` | REFUND | refund_full | bearer_token | application/json |
| `reversal` | `POST /reversal` | REFUND | reversal | bearer_token | application/json |
| `statement` | `GET /statement` | SETTLEMENT_FETCH | settlement | bearer_token | text/csv, application/json, application/vnd.openxmlformats-officedocument.spreadsheetml.sheet |

### Quick facts

| Item | Value |
| :--- | :--- |
| Auth profile(s) | `bearer_token` (PERMANENT_TOKEN) |
| Amount profile | scale `100`, precision `2`, rounding `NEAREST`, wire format `STRING_DECIMAL`, `LYD` |
| Amount range | `1.0000` – `10000.0000` LYD |
| Webhook signing | `HMAC_SHA256` `TIMESTAMP_DOT_RAW_BODY` (`X-Signature`) |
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
- Manifest: [manifest.json](../../../../provider-contracts/mobicash/v1/manifest.json)

Regenerate with:

```bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
```
