<!-- GENERATED FILE. Source: provider-contracts/tlync/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Tadawul T-LYNC — Provider Contract (tlync · v1)

**العنوان:** تي لينك — عقد المزوّد `tlync` الإصدار `v1`.

> REDIRECT hosted checkout with signed callbacks and receipt inquiry.

This package is the versioned provider contract for **Tadawul T-LYNC** (تي لينك). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is [provider-contracts/tlync/v1/manifest.json](../../../../provider-contracts/tlync/v1/manifest.json).

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | `tlync` |
| Provider family | `tlync` |
| Contract version | `v1` (schema `1.0`) |
| Display name (EN) | Tadawul T-LYNC |
| Display name (AR) | تي لينك |
| Operator | Tadawul |
| Kind / country | DIRECT / LY |
| Status | supported |
| Runtime descriptor rail / gateway | `tlync` / `tlync` |
| Aliases | `t-lync`, `tadawul`, `tdsp`, `tlync` |
| Legacy emulator base path | `/rails/tlync` |
| Versioned provider base path | `/providers/tlync/v1` |
| Blueprint keys | `mypay-tlync-redirect` |
| Blueprint rail code | `tlync` |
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
| `credential_check` | Credential check | CREDENTIAL_CHECK | Yes | credential_endpoint | `credential_check` |
| `pre_initiate` | Pre-initiate validation | PRE_INITIATE | Yes | validation_endpoint | `pre_initiate` |
| `initiate` | Initiate payment | INITIATE | Yes | provider_endpoint | `initiate` |
| `submit` | Submit / confirm payment | SUBMIT | Yes | confirmation_endpoint | `submit` |
| `verify` | Verify / inquiry | VERIFY | Yes | post_inquiry | `submit` |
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
| `initiate` | `POST /payment/create` | INITIATE | initiate | api_key | application/json, multipart/form-data |
| `submit` | `POST /receipt/transaction` | SUBMIT | submit | api_key | application/json, multipart/form-data |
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
- Manifest: [manifest.json](../../../../provider-contracts/tlync/v1/manifest.json)

Regenerate with:

```bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
```
