<!-- GENERATED FILE. Source: provider-contracts/*/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Provider Contracts Index

Generated provider manuals, OpenAPI 3.1 and AsyncAPI 3.0 documents for the 20 emulated provider families supported by Fake Rails (`backend-rs/bins/fake-rails-rs`). Every provider has a versioned manifest at `provider-contracts/<provider>/v1/manifest.json`.

- **Providers:** 20
- **Contract version:** `v1`
- **Collection modes covered:** `DEEP_LINK`, `EMBEDDED`, `HYBRID`, `OTP_PULL`, `PAY_CODE`, `PUSH_APPROVAL`, `QR_DISPLAY`, `REDIRECT`
- **Auth profile types covered:** `API_KEY`, `BASIC`, `MUTUAL_TLS`, `PERMANENT_TOKEN`, `REQUEST_SIGNATURE`, `TOKEN_ENDPOINT`
- **Webhook event names covered:** `payment.cancelled`, `payment.failed`, `payment.paid`, `payment.refunded`, `payment.reversed`, `payment.voided`
- **Source of truth:** [`provider-contracts/`](../provider-contracts/README.md)

## Generated output policy

Do not hand-edit anything under `docs/providers/`. Edit the manifest under `provider-contracts/` then run:

```bash
bun scripts/provider-contracts/build.ts          # regenerate docs/providers/**
bun scripts/provider-contracts/build.ts --check  # fail if any manifest or generated file drifts
```

## Providers

| Provider | Display name (EN) | Display name (AR) | Rail code | Gateway code | Collection modes | Auth | Webhook signing | Machine-readable |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| [`cbl_lypay`](cbl_lypay/v1/README.md) | CBL LYPay | لاي باي | `ly_pay` | `cbl_lypay` | `QR_DISPLAY`, `PUSH_APPROVAL` | TOKEN_ENDPOINT | HMAC_SHA256 X-Signature | [OpenAPI](cbl_lypay/v1/openapi.json) · [AsyncAPI](cbl_lypay/v1/asyncapi.json) |
| [`dpay`](dpay/v1/README.md) | DPay | دي باي | `dpay` | `dpay` | `OTP_PULL`, `REDIRECT`, `EMBEDDED`, `HYBRID` | API_KEY | HMAC_SHA256 X-DPay-Signature | [OpenAPI](dpay/v1/openapi.json) · [AsyncAPI](dpay/v1/asyncapi.json) |
| [`edfali`](edfali/v1/README.md) | Edfali | إدفالي | `edfali` | `edfali` | `OTP_PULL` | API_KEY | HMAC_SHA256 X-Signature | [OpenAPI](edfali/v1/openapi.json) · [AsyncAPI](edfali/v1/asyncapi.json) |
| [`evo_pay`](evo_pay/v1/README.md) | Evo Pay | إيفو باي | `evopay` | `evo_pay` | `QR_DISPLAY`, `PUSH_APPROVAL`, `REDIRECT` | API_KEY | RSA_SHA256 X-Signature | [OpenAPI](evo_pay/v1/openapi.json) · [AsyncAPI](evo_pay/v1/asyncapi.json) |
| [`gpay_libya`](gpay_libya/v1/README.md) | GPay Libya | جي باي ليبيا | `gpay_libya` | `gpay_libya` | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK`, `HYBRID` | REQUEST_SIGNATURE | HMAC_SHA256 X-Signature | [OpenAPI](gpay_libya/v1/openapi.json) · [AsyncAPI](gpay_libya/v1/asyncapi.json) |
| [`hawelli`](hawelli/v1/README.md) | Hawelli | هويلي | `hawelli` | `hawelli` | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK`, `HYBRID` | API_KEY | HMAC_SHA256 X-Signature | [OpenAPI](hawelli/v1/openapi.json) · [AsyncAPI](hawelli/v1/asyncapi.json) |
| [`libyana`](libyana/v1/README.md) | Libyana | ليبيانا | `libyana` | `libyana` | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK`, `HYBRID` | API_KEY | HMAC_SHA256 X-Signature | [OpenAPI](libyana/v1/openapi.json) · [AsyncAPI](libyana/v1/asyncapi.json) |
| [`masrefy`](masrefy/v1/README.md) | Masrefy Pay | مصرفي باي | `masrefy_pay` | `masrefy` | `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE`, `HYBRID` | API_KEY | HMAC_SHA256 X-Signature | [OpenAPI](masrefy/v1/openapi.json) · [AsyncAPI](masrefy/v1/asyncapi.json) |
| [`moamalat`](moamalat/v1/README.md) | Moamalat NPG | معاملات NPG | `moamalat` | `moamalat` | `EMBEDDED`, `REDIRECT` | REQUEST_SIGNATURE | HMAC_SHA256 X-Signature | [OpenAPI](moamalat/v1/openapi.json) · [AsyncAPI](moamalat/v1/asyncapi.json) |
| [`mobicash`](mobicash/v1/README.md) | MobiCash | موبي كاش | `mobicash` | `mobicash` | `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE`, `HYBRID` | PERMANENT_TOKEN | HMAC_SHA256 X-Signature | [OpenAPI](mobicash/v1/openapi.json) · [AsyncAPI](mobicash/v1/asyncapi.json) |
| [`mpgs`](mpgs/v1/README.md) | MPGS (Visa/Mastercard) | MPGS (فيزا وماستركارد) | `mpgs` | `mpgs` | `EMBEDDED`, `REDIRECT` | BASIC | HMAC_SHA256 X-Notification-Secret | [OpenAPI](mpgs/v1/openapi.json) · [AsyncAPI](mpgs/v1/asyncapi.json) |
| [`mypay`](mypay/v1/README.md) | MyPay | ماي باي | `mypay` | `mypay` | `REDIRECT` | TOKEN_ENDPOINT | HMAC_SHA256 X-MYPAY-SIGNATURE | [OpenAPI](mypay/v1/openapi.json) · [AsyncAPI](mypay/v1/asyncapi.json) |
| [`neompay`](neompay/v1/README.md) | NeomPay | نيوم باي | `neompay` | `neompay` | `OTP_PULL`, `PUSH_APPROVAL`, `QR_DISPLAY`, `HYBRID` | MUTUAL_TLS | HMAC_SHA256 X-Signature | [OpenAPI](neompay/v1/openapi.json) · [AsyncAPI](neompay/v1/asyncapi.json) |
| [`numo_pay`](numo_pay/v1/README.md) | Numo Pay | نومو باي | `numo_pay` | `numo_pay` | `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK`, `HYBRID` | API_KEY | HMAC_SHA256 X-Signature | [OpenAPI](numo_pay/v1/openapi.json) · [AsyncAPI](numo_pay/v1/asyncapi.json) |
| [`onepay`](onepay/v1/README.md) | OnePay | ون باي | `onepay` | `onepay` | `QR_DISPLAY`, `PAY_CODE`, `OTP_PULL`, `HYBRID` | MUTUAL_TLS | HMAC_SHA256 X-Signature | [OpenAPI](onepay/v1/openapi.json) · [AsyncAPI](onepay/v1/asyncapi.json) |
| [`plutu`](plutu/v1/README.md) | Plutu | بلوتو | `plutu` | `plutu` | `OTP_PULL`, `REDIRECT` | API_KEY | HMAC_SHA256 X-Plutu-Signature | [OpenAPI](plutu/v1/openapi.json) · [AsyncAPI](plutu/v1/asyncapi.json) |
| [`sadad`](sadad/v1/README.md) | Sadad | سداد | `sadad` | `sadad` | `OTP_PULL` | PERMANENT_TOKEN | HMAC_SHA256 X-Signature | [OpenAPI](sadad/v1/openapi.json) · [AsyncAPI](sadad/v1/asyncapi.json) |
| [`sahara`](sahara/v1/README.md) | Sahara Pay | صحراء باي | `sahara_pay` | `sahara` | `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE`, `HYBRID` | PERMANENT_TOKEN | HMAC_SHA256 X-Signature | [OpenAPI](sahara/v1/openapi.json) · [AsyncAPI](sahara/v1/asyncapi.json) |
| [`tlync`](tlync/v1/README.md) | Tadawul T-LYNC | تي لينك | `tlync` | `tlync` | `REDIRECT` | API_KEY | HMAC_SHA256 X-Signature | [OpenAPI](tlync/v1/openapi.json) · [AsyncAPI](tlync/v1/asyncapi.json) |
| [`yussor`](yussor/v1/README.md) | Yussor Pay | يوسور | `yussor_pay` | `yussor` | `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE`, `HYBRID` | API_KEY | HMAC_SHA256 X-Signature | [OpenAPI](yussor/v1/openapi.json) · [AsyncAPI](yussor/v1/asyncapi.json) |

## Documentation set per provider

Each provider directory contains:

- `README.md` — overview, aliases, capabilities, operations, endpoints, quick facts
- `authentication.md` — auth profiles, request example, inbound verification, rotation
- `endpoints.md` — endpoint catalogue, schemas, status maps, error maps, hosted/SDK surfaces
- `lifecycle.md` — canonical FSM, transitions, wire status map, holds/refunds
- `webhooks.md` — envelope, signing, correlation, events, retry/ack, channels
- `errors.md` — error envelope, catalogue and per-endpoint error maps
- `testing.md` — test accounts/personas, scenarios, magic inputs, chaos modes
- `reconciliation.md` — settlement statements, columns, CSV rules, clearing
- `examples.md` — request/response and webhook examples
- `changelog.md` — released contract version history
- `openapi.json` — OpenAPI 3.1.0 specification
- `asyncapi.json` — AsyncAPI 3.0.0 webhook specification
- `ar/README.md`, `ar/getting-started.md`, `ar/authentication.md`, `ar/errors.md` — Arabic overview, quick start, authentication and errors (OD-11)
