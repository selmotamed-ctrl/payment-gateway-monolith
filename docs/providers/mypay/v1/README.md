<!-- GENERATED FILE. Source: provider-contracts/mypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# MyPay — Provider Contract (mypay · v1)

**العنوان:** ماي باي — عقد المزوّد `mypay` الإصدار `v1`.

> REDIRECT hosted checkout with signed callbacks and receipt inquiry.

This package is the versioned provider contract for **MyPay** (ماي باي). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is [provider-contracts/mypay/v1/manifest.json](../../../../provider-contracts/mypay/v1/manifest.json).

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | `mypay` |
| Provider family | `mypay` |
| Contract version | `v1` (schema `1.0`) |
| Display name (EN) | MyPay |
| Display name (AR) | ماي باي |
| Operator | MyPay |
| Kind / country | AGGREGATOR / LY |
| Status | supported |
| Runtime descriptor rail / gateway | `mypay` / `mypay` |
| Aliases | `mypay`, `mypay aggregator` |
| Legacy emulator base path | `/rails/mypay` |
| Versioned provider base path | `/providers/mypay/v1` |
| Blueprint keys | `mypay-tlync-redirect` |
| Blueprint rail code | `mypay` |
| Collection modes | `REDIRECT` |

### Collection modes

| Mode | Meaning | Customer action |
| :--- | :--- | :--- |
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
| qr | No |
| payCode | No |
| deepLink | No |
| pushApproval | No |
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
| `token_endpoint` | `POST /oauth/token` | CREDENTIAL_CHECK | credential_check | token_auth | application/x-www-form-urlencoded, application/json |
| `initiate` | `POST /payment/create` | INITIATE | initiate | token_auth | application/json, multipart/form-data |
| `submit` | `POST /payment/{payment_id}/confirm` | SUBMIT | submit | token_auth | application/json, multipart/form-data |
| `verify` | `GET /status/{reference}` | VERIFY | verify | token_auth | application/json |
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
| Amount profile | scale `100`, precision `2`, rounding `NEAREST`, wire format `STRING_DECIMAL`, `LYD` |
| Amount range | `1.0000` – `10000.0000` LYD |
| Webhook signing | `HMAC_SHA256` `RAW_BODY` (`X-MYPAY-SIGNATURE`) |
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
- Manifest: [manifest.json](../../../../provider-contracts/mypay/v1/manifest.json)

Regenerate with:

```bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
```
