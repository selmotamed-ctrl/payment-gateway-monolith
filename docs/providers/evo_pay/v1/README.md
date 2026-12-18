<!-- GENERATED FILE. Source: provider-contracts/evo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Evo Pay — Provider Contract (evo_pay · v1)

**العنوان:** إيفو باي — عقد المزوّد `evo_pay` الإصدار `v1`.

> EMBEDDED and REDIRECT multi-currency card and wallet checkout.

This package is the versioned provider contract for **Evo Pay** (إيفو باي). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is [provider-contracts/evo_pay/v1/manifest.json](../../../../provider-contracts/evo_pay/v1/manifest.json).

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | `evo_pay` |
| Provider family | `evo_pay` |
| Contract version | `v1` (schema `1.0`) |
| Display name (EN) | Evo Pay |
| Display name (AR) | إيفو باي |
| Operator | Evo Wallet |
| Kind / country | DIRECT / LY |
| Status | supported |
| Runtime descriptor rail / gateway | `evopay` / `evo_pay` |
| Aliases | `evo wallet`, `evo_pay`, `evopay` |
| Legacy emulator base path | `/rails/evo_pay` |
| Versioned provider base path | `/providers/evo_pay/v1` |
| Blueprint keys | `mpgs-evo-pay` |
| Blueprint rail code | `evo_pay` |
| Collection modes | `QR_DISPLAY`, `PUSH_APPROVAL`, `REDIRECT` |

### Collection modes

| Mode | Meaning | Customer action |
| :--- | :--- | :--- |
| `QR_DISPLAY` | Checkout shows an EMVCo-style QR payload for the payer's bank/wallet app. | Scan the QR code with a wallet/bank app. |
| `PUSH_APPROVAL` | Provider sends a push notification/wallet approval request to the payer's device. | Tap approve/decline in the wallet app (simulated in the tester portal). |
| `REDIRECT` | Payer is redirected to the provider hosted checkout page and returns to the merchant. | Complete payment on the provider's hosted page. |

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
| `submit` | Submit / confirm payment | SUBMIT | Yes | inquiry_or_callback_confirmation | `payment_status` |
| `verify` | Verify / inquiry | VERIFY | Yes | status_inquiry | `payment_status` |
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
| `initiate` | `POST /Payment` | INITIATE | initiate | api_key | application/json, multipart/form-data |
| `payment_status` | `GET /Payment/{payment_id}` | SUBMIT | submit | api_key | application/json |
| `credential_check` | `GET /credential/check` | CREDENTIAL_CHECK | credential_check | api_key | application/json |
| `pre_initiate` | `POST /pre-initiate` | PRE_INITIATE | pre_initiate | api_key | application/json |
| `cancel` | `POST /cancel` | CANCEL | cancel | api_key | application/json |
| `void` | `POST /void` | VOID | void | api_key | application/json |
| `capture` | `POST /capture` | CAPTURE | capture | api_key | application/json |
| `refund` | `POST /refund` | REFUND | refund_full | api_key | application/json |
| `reversal` | `POST /reversal` | REFUND | reversal | api_key | application/json |
| `statement` | `GET /statement` | SETTLEMENT_FETCH | settlement | api_key | text/csv, application/json, application/vnd.openxmlformats-officedocument.spreadsheetml.sheet |

### Quick facts

| Item | Value |
| :--- | :--- |
| Auth profile(s) | `api_key` (API_KEY) |
| Amount profile | scale `100`, precision `2`, rounding `NEAREST`, wire format `STRING_DECIMAL`, `LYD` |
| Amount range | `1.0000` – `10000.0000` LYD |
| Webhook signing | `RSA_SHA256` `JSON_CANONICAL` (`X-Signature`) |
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
- Manifest: [manifest.json](../../../../provider-contracts/evo_pay/v1/manifest.json)

Regenerate with:

```bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
```
