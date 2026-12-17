<!-- GENERATED FILE. Source: provider-contracts/mypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Webhooks — MyPay

Webhooks are signed outbound HTTPS callbacks delivered from Fake Rails to the merchant/core inbound endpoint bound to the same execution plane. The provider never reaches across planes.

## Envelope

- **Content type:** `application/json`
- **Event field:** `event`
- **Correlation fields:** `our_reference`, `reference`, `provider_reference`, `transaction_id`, `network_reference`

```json
{
  "event": "payment.paid",
  "reference": "REF-DEMO-001",
  "our_reference": "REF-DEMO-001",
  "provider_reference": "FK-MYPAY-DEMO-0001",
  "transaction_id": "FK-MYPAY-DEMO-0001",
  "network_reference": null,
  "amount": "10.5000",
  "currency": "LYD",
  "status": "PAID",
  "env": "SANDBOX",
  "environment": "SANDBOX"
}
```

## Signing

| Property | Value |
| :--- | :--- |
| `profileId` | MYPAY_SIGNATURE |
| `algorithm` | HMAC_SHA256 |
| `canonicalizationMode` | RAW_BODY |
| `outputEncoding` | HEX_LOWER |
| `secretEncoding` | UTF8 |
| `signatureHeader` | X-MYPAY-SIGNATURE |
| `timestampHeader` | — |
| `timestampToleranceSeconds` | 0 |
| `canonicalString` | raw request body bytes (no re-serialization) |
| `verificationSteps` | ["Read the raw request body bytes.","Compute HMAC-SHA256(secret, rawBody) as HEX_LOWER and compare in constant time with X-MYPAY-SIGNATURE.","Correlate custom_ref and dedupe by transaction_id."] |

### Verification steps

1. Read the raw request body bytes.
2. Compute HMAC-SHA256(secret, rawBody) as HEX_LOWER and compare in constant time with X-MYPAY-SIGNATURE.
3. Correlate custom_ref and dedupe by transaction_id.

### Reproducible signing profile

```json
{
  "profileId": "MYPAY_SIGNATURE",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "RAW_BODY",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-MYPAY-SIGNATURE",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "canonicalString": "raw request body bytes (no re-serialization)"
}
```

## Correlation and deduplication

```json
{
  "referenceField": "reference",
  "providerReferenceField": "custom_ref",
  "dedupeKeyField": "transaction_id",
  "attemptLookup": "our_reference",
  "strategy": "Verify signature and correlation field, resolve the attempt/integration within the same execution plane, then deduplicate before side effects.",
  "mustInquireWhenChannelRequires": true
}
```

## Events

| Event | Description | Wire status | Canonical status |
| :--- | :--- | :--- | :--- |
| `payment.paid` | Payment captured/settled successfully. | PAID | CAPTURED |
| `payment.refunded` | Payment refunded (full or partial). | REFUNDED | REFUNDED |
| `payment.failed` | Payment declined or failed terminally. | FAILED | DECLINED |
| `payment.cancelled` | Payment cancelled before completion. | CANCELLED | CANCELLED |
| `payment.voided` | Authorization voided before capture. | VOIDED | VOIDED |
| `payment.reversed` | Payment reversed / chargeback outcome recorded. | REVERSED | CHARGEBACK_REVERSED |

## Retry and acknowledgement

### Retry policy

```json
{
  "maxAttempts": 5,
  "backoffSeconds": [
    1,
    2,
    4,
    8,
    16
  ],
  "deliverySemantics": "at-least-once",
  "duplicatePossible": true,
  "ordering": "not guaranteed",
  "targetAllowlist": "CORE_INBOUND_BASE_URL host plus explicit webhook allowed hosts; validated at creation and send time."
}
```

### Acknowledgement

```json
{
  "status": 200,
  "expected": "any 2xx response within the timeout",
  "timeoutMs": 10000,
  "retryOn": "network error, 429 or 5xx",
  "body": "{\"status\":\"acknowledged\"}"
}
```

## Blueprint confirmation channels

| Type | Rail | Path token | Verify method | Signature header | Timestamp tolerance | Event map | Must inquire | Ack status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| WEBHOOK | mypay | `mypay-webhook` | HMAC_BODY | X-MYPAY-SIGNATURE | 0 | {"PAID":"SUCCEEDED","FAILED":"FAILED","PENDING":"VERIFYING"} | false | 200 |
| RETURN_URL | mypay | `mypay-return` | NONE_PLUS_INQUIRY | — | 300 | {} | true | 200 |
| POLL | mypay | `mypay-poll` | NONE_PLUS_INQUIRY | — | 300 | {} | true | 200 |
