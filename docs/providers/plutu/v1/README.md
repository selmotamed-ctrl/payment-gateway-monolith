<!-- GENERATED FILE. Source: provider-contracts/plutu/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Plutu — Provider Contract (plutu · v1)

**العنوان:** بلوتو — عقد المزوّد `plutu` الإصدار `v1`.

> Plutu emulated provider contract covering OTP_PULL, REDIRECT collection modes, plutu auth, lifecycle, webhooks and settlement.

This package is the versioned provider contract for **Plutu** (بلوتو). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is [provider-contracts/plutu/v1/manifest.json](../../../../provider-contracts/plutu/v1/manifest.json).

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | `plutu` |
| Provider family | `plutu` |
| Contract version | `v1` (schema `1.0`) |
| Display name (EN) | Plutu |
| Display name (AR) | بلوتو |
| Operator | Plutu |
| Kind / country | AGGREGATOR / LY |
| Status | supported |
| Runtime descriptor rail / gateway | `plutu` / `plutu` |
| Aliases | `plutu` |
| Legacy emulator base path | `/rails/plutu` |
| Versioned provider base path | `/providers/plutu/v1` |
| Blueprint keys | — (descriptor-only family) |
| Blueprint rail code | — |
| Collection modes | `OTP_PULL`, `REDIRECT` |

### Collection modes

| Mode | Meaning | Customer action |
| :--- | :--- | :--- |
| `OTP_PULL` | Provider sends an SMS OTP; the payer enters it on the checkout page. | Read the OTP on the registered phone and submit it. |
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
| `initiate` | Initiate payment | INITIATE | Yes | provider_submode_endpoints | `initiate_edfali`, `initiate_sadad`, `initiate_redirect` |
| `submit` | Submit / confirm payment | SUBMIT | Yes | provider_submode_endpoints | `submit_edfali`, `submit_sadad` |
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
| `initiate_edfali` | `POST /edfali/verify` | INITIATE | initiate | api_key | application/json, multipart/form-data |
| `submit_edfali` | `POST /edfali/confirm` | SUBMIT | submit | api_key | application/json, multipart/form-data |
| `initiate_sadad` | `POST /sadad/verify` | INITIATE | initiate | api_key | application/json, multipart/form-data |
| `submit_sadad` | `POST /sadad/confirm` | SUBMIT | submit | api_key | application/json, multipart/form-data |
| `initiate_redirect` | `POST /tlync/create` | INITIATE | initiate | api_key | application/json, multipart/form-data |
| `verify` | `GET /status/{reference}` | VERIFY | verify | api_key | application/json |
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
| Webhook signing | `HMAC_SHA256` `SORTED_VALUES_HASH` (`X-Plutu-Signature`) |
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
- Manifest: [manifest.json](../../../../provider-contracts/plutu/v1/manifest.json)

Regenerate with:

```bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
```
