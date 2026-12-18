<!-- GENERATED FILE. Source: provider-contracts/mpgs/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# MPGS (Visa/Mastercard) — Provider Contract (mpgs · v1)

**العنوان:** MPGS (فيزا وماستركارد) — عقد المزوّد `mpgs` الإصدار `v1`.

> EMBEDDED and REDIRECT multi-currency card and wallet checkout.

This package is the versioned provider contract for **MPGS (Visa/Mastercard)** (MPGS (فيزا وماستركارد)). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is [provider-contracts/mpgs/v1/manifest.json](../../../../provider-contracts/mpgs/v1/manifest.json).

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | `mpgs` |
| Provider family | `mpgs` |
| Contract version | `v1` (schema `1.0`) |
| Display name (EN) | MPGS (Visa/Mastercard) |
| Display name (AR) | MPGS (فيزا وماستركارد) |
| Operator | MPGS |
| Kind / country | DIRECT / LY |
| Status | supported |
| Runtime descriptor rail / gateway | `mpgs` / `mpgs` |
| Aliases | `3ds2`, `mastercard`, `mpgs`, `visa` |
| Legacy emulator base path | `/rails/mpgs` |
| Versioned provider base path | `/providers/mpgs/v1` |
| Blueprint keys | `mpgs-evo-pay` |
| Blueprint rail code | `mpgs` |
| Collection modes | `EMBEDDED`, `REDIRECT` |

### Collection modes

| Mode | Meaning | Customer action |
| :--- | :--- | :--- |
| `EMBEDDED` | Provider widget/lightbox/iframe opens over the checkout page; card data stays in the provider frame. | Enter card details in the embedded provider frame. |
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
| embeddedWidget | Yes |
| qr | No |
| payCode | No |
| deepLink | No |
| pushApproval | No |
| sdk | Yes |
| multipleCurrencies | No |

### Operations

| Operation | Name | Phase | Supported | Mode | Endpoints |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `credential_check` | Credential check | CREDENTIAL_CHECK | Yes | credential_endpoint | `credential_check` |
| `pre_initiate` | Pre-initiate validation | PRE_INITIATE | Yes | validation_endpoint | `pre_initiate` |
| `initiate` | Initiate payment | INITIATE | Yes | provider_endpoint | `initiate` |
| `submit` | Submit / confirm payment | SUBMIT | Yes | inquiry_or_callback_confirmation | `order_status` |
| `verify` | Verify / inquiry | VERIFY | Yes | status_inquiry | `order_status` |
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
| `initiate` | `POST /checkout/sessions` | INITIATE | initiate | basic_auth | application/json, multipart/form-data |
| `order_status` | `GET /order/{order_id}` | SUBMIT | submit | basic_auth | application/json |
| `credential_check` | `GET /credential/check` | CREDENTIAL_CHECK | credential_check | basic_auth | application/json |
| `pre_initiate` | `POST /pre-initiate` | PRE_INITIATE | pre_initiate | basic_auth | application/json |
| `cancel` | `POST /cancel` | CANCEL | cancel | basic_auth | application/json |
| `void` | `POST /void` | VOID | void | basic_auth | application/json |
| `capture` | `POST /capture` | CAPTURE | capture | basic_auth | application/json |
| `refund` | `POST /refund` | REFUND | refund_full | basic_auth | application/json |
| `reversal` | `POST /reversal` | REFUND | reversal | basic_auth | application/json |
| `statement` | `GET /statement` | SETTLEMENT_FETCH | settlement | basic_auth | text/csv, application/json, application/vnd.openxmlformats-officedocument.spreadsheetml.sheet |

### Quick facts

| Item | Value |
| :--- | :--- |
| Auth profile(s) | `basic_auth` (BASIC) |
| Amount profile | scale `100`, precision `2`, rounding `NEAREST`, wire format `STRING_DECIMAL`, `LYD` |
| Amount range | `1.0000` – `20000.0000` LYD |
| Webhook signing | `HMAC_SHA256` `RAW_BODY` (`X-Notification-Secret`) |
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
- Manifest: [manifest.json](../../../../provider-contracts/mpgs/v1/manifest.json)

Regenerate with:

```bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
```
