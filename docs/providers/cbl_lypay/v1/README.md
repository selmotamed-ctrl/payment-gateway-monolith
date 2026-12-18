<!-- GENERATED FILE. Source: provider-contracts/cbl_lypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# CBL LYPay — Provider Contract (cbl_lypay · v1)

**العنوان:** لاي باي — عقد المزوّد `cbl_lypay` الإصدار `v1`.

> QR_DISPLAY and PUSH_APPROVAL with synchronous confirmation, webhook, and enquiry.

This package is the versioned provider contract for **CBL LYPay** (لاي باي). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is [provider-contracts/cbl_lypay/v1/manifest.json](../../../../provider-contracts/cbl_lypay/v1/manifest.json).

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | `cbl_lypay` |
| Provider family | `cbl_lypay` |
| Contract version | `v1` (schema `1.0`) |
| Display name (EN) | CBL LYPay |
| Display name (AR) | لاي باي |
| Operator | Central Bank of Libya |
| Kind / country | DIRECT / LY |
| Status | supported |
| Runtime descriptor rail / gateway | `ly_pay` / `cbl_lypay` |
| Aliases | `cbl instant payment`, `cbl_lypay`, `ly_pay`, `lypay` |
| Legacy emulator base path | `/rails/cbl_lypay` |
| Versioned provider base path | `/providers/cbl_lypay/v1` |
| Blueprint keys | `cbl-lypay` |
| Blueprint rail code | `lypay` |
| Collection modes | `QR_DISPLAY`, `PUSH_APPROVAL` |

### Collection modes

| Mode | Meaning | Customer action |
| :--- | :--- | :--- |
| `QR_DISPLAY` | Checkout shows an EMVCo-style QR payload for the payer's bank/wallet app. | Scan the QR code with a wallet/bank app. |
| `PUSH_APPROVAL` | Provider sends a push notification/wallet approval request to the payer's device. | Tap approve/decline in the wallet app (simulated in the tester portal). |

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
| `credential_check` | Credential check | CREDENTIAL_CHECK | Yes | token_endpoint_and_probe | `credential_check`, `token_endpoint` |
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
| `credential_check` | `GET /credential/check` | CREDENTIAL_CHECK | credential_check | token_auth | application/json |
| `token_endpoint` | `POST /api/v1/auth/token` | CREDENTIAL_CHECK | credential_check | token_auth | application/x-www-form-urlencoded, application/json |
| `initiate` | `POST /api/v1/payments/funds-transfers` | INITIATE | initiate | token_auth | application/json, multipart/form-data |
| `submit` | `POST /api/v1/payments/funds-transfers/{transfer_uuid}/confirm` | SUBMIT | submit | token_auth | application/json, multipart/form-data |
| `verify` | `GET /api/v1/payments/funds-transfers/enquiry` | VERIFY | verify | token_auth | application/json |
| `pre_initiate` | `POST /pre-initiate` | PRE_INITIATE | pre_initiate | token_auth | application/json |
| `cancel` | `POST /cancel` | CANCEL | cancel | token_auth | application/json |
| `void` | `POST /void` | VOID | void | token_auth | application/json |
| `capture` | `POST /capture` | CAPTURE | capture | token_auth | application/json |
| `refund` | `POST /refund` | REFUND | refund_full | token_auth | application/json |
| `reversal` | `POST /reversal` | REFUND | reversal | token_auth | application/json |
| `statement` | `GET /statement` | SETTLEMENT_FETCH | settlement | token_auth | text/csv, application/json, application/vnd.openxmlformats-officedocument.spreadsheetml.sheet |

### Quick facts

| Item | Value |
| :--- | :--- |
| Auth profile(s) | `token_auth` (TOKEN_ENDPOINT) |
| Amount profile | scale `1`, precision `3`, rounding `NONE`, wire format `STRING_DECIMAL`, `LYD` |
| Amount range | `0.1000` – `100000.0000` LYD |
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
- Manifest: [manifest.json](../../../../provider-contracts/cbl_lypay/v1/manifest.json)

Regenerate with:

```bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
```
