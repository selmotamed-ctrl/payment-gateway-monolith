<!-- GENERATED FILE. Source: provider-contracts/neompay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# NeomPay — Provider Contract (neompay · v1)

**العنوان:** نيوم باي — عقد المزوّد `neompay` الإصدار `v1`.

> INTERNAL PUSH_APPROVAL, OTP_PULL, and QR_DISPLAY wallet rail.

This package is the versioned provider contract for **NeomPay** (نيوم باي). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is [provider-contracts/neompay/v1/manifest.json](../../../../provider-contracts/neompay/v1/manifest.json).

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | `neompay` |
| Provider family | `neompay` |
| Contract version | `v1` (schema `1.0`) |
| Display name (EN) | NeomPay |
| Display name (AR) | نيوم باي |
| Operator | Neom |
| Kind / country | INTERNAL / LY |
| Status | supported |
| Runtime descriptor rail / gateway | `neompay` / `neompay` |
| Aliases | `neom wallet`, `neompay`, `neompay_wallet` |
| Legacy emulator base path | `/rails/neompay` |
| Versioned provider base path | `/providers/neompay/v1` |
| Blueprint keys | `neompay-internal` |
| Blueprint rail code | `neompay_wallet` |
| Collection modes | `OTP_PULL`, `PUSH_APPROVAL`, `QR_DISPLAY`, `HYBRID` |

### Collection modes

| Mode | Meaning | Customer action |
| :--- | :--- | :--- |
| `OTP_PULL` | Provider sends an SMS OTP; the payer enters it on the checkout page. | Read the OTP on the registered phone and submit it. |
| `PUSH_APPROVAL` | Provider sends a push notification/wallet approval request to the payer's device. | Tap approve/decline in the wallet app (simulated in the tester portal). |
| `QR_DISPLAY` | Checkout shows an EMVCo-style QR payload for the payer's bank/wallet app. | Scan the QR code with a wallet/bank app. |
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
| deepLink | No |
| pushApproval | Yes |
| sdk | No |
| multipleCurrencies | No |

### Operations

| Operation | Name | Phase | Supported | Mode | Endpoints |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `credential_check` | Credential check | CREDENTIAL_CHECK | Yes | credential_endpoint | `credential_check` |
| `pre_initiate` | Pre-initiate validation | PRE_INITIATE | Yes | validation_endpoint | `pre_initiate` |
| `initiate` | Initiate payment | INITIATE | Yes | provider_endpoint | `initiate` |
| `submit` | Submit / confirm payment | SUBMIT | Yes | provider_submode_endpoints | `submit_otp`, `submit_push`, `submit_qr` |
| `verify` | Verify / inquiry | VERIFY | Yes | status_inquiry | `submit_qr` |
| `cancel` | Cancel payment | CANCEL | Yes | cancel_endpoint | `cancel` |
| `void` | Void payment | VOID | Yes | void_endpoint | `void` |
| `capture` | Capture authorized funds | CAPTURE | Yes | explicit_capture_endpoint_with_implicit_on_confirm | `capture` |
| `refund_full` | Full refund | REFUND | Yes | refund_endpoint_full_amount | `refund` |
| `refund_partial` | Partial refund | REFUND | Yes | refund_endpoint_partial_amount | `refund` |
| `reversal` | Reversal / chargeback reversal | REFUND | Yes | reversal_endpoint | `reversal` |
| `settlement` | Settlement statement fetch | SETTLEMENT_FETCH | Yes | statement_fetch | `ledger_export`, `statement` |

### Endpoints

| Endpoint | Method & path | Phase | Operation | Auth | Content types |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `initiate` | `POST /payments/requests` | INITIATE | initiate | mutual_tls | application/json, multipart/form-data |
| `submit_otp` | `POST /payments/{request_id}/confirm` | SUBMIT | submit | mutual_tls | application/json, multipart/form-data |
| `submit_push` | `GET /payments/requests/{request_id}` | SUBMIT | submit | mutual_tls | application/json |
| `submit_qr` | `GET /payments/by-reference/{our_reference}` | SUBMIT | submit | mutual_tls | application/json |
| `ledger_export` | `GET /ledger-export` | SETTLEMENT_FETCH | settlement | mutual_tls | application/json |
| `credential_check` | `GET /credential/check` | CREDENTIAL_CHECK | credential_check | mutual_tls | application/json |
| `pre_initiate` | `POST /pre-initiate` | PRE_INITIATE | pre_initiate | mutual_tls | application/json |
| `cancel` | `POST /cancel` | CANCEL | cancel | mutual_tls | application/json |
| `void` | `POST /void` | VOID | void | mutual_tls | application/json |
| `capture` | `POST /capture` | CAPTURE | capture | mutual_tls | application/json |
| `refund` | `POST /refund` | REFUND | refund_full | mutual_tls | application/json |
| `reversal` | `POST /reversal` | REFUND | reversal | mutual_tls | application/json |
| `statement` | `GET /statement` | SETTLEMENT_FETCH | settlement | mutual_tls | text/csv, application/json, application/vnd.openxmlformats-officedocument.spreadsheetml.sheet |

### Quick facts

| Item | Value |
| :--- | :--- |
| Auth profile(s) | `mutual_tls` (MUTUAL_TLS) |
| Amount profile | scale `1`, precision `3`, rounding `NONE`, wire format `STRING_DECIMAL`, `LYD` |
| Amount range | `0.1000` – `50000.0000` LYD |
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
- Manifest: [manifest.json](../../../../provider-contracts/neompay/v1/manifest.json)

Regenerate with:

```bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
```
