<!-- GENERATED FILE. Source: provider-contracts/edfali/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Webhooks — Edfali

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
  "provider_reference": "FK-EDFALI-DEMO-0001",
  "transaction_id": "FK-EDFALI-DEMO-0001",
  "network_reference": null,
  "amount": "10.5000",
  "currency": "LYD",
  "status": "SUCCESS",
  "env": "SANDBOX",
  "environment": "SANDBOX"
}
```

## Signing

| Property | Value |
| :--- | :--- |
| `profileId` | PLUTU_CALLBACK_HASH |
| `algorithm` | HMAC_SHA256 |
| `canonicalizationMode` | SORTED_VALUES_HASH |
| `outputEncoding` | HEX_UPPER |
| `secretEncoding` | UTF8 |
| `signatureHeader` | X-Signature |
| `timestampHeader` | — |
| `timestampToleranceSeconds` | 0 |
| `canonicalString` | sorted leaf values of the callback fields hashed with HMAC-SHA256 (hashed field excluded). |
| `verificationSteps` | ["Read the raw callback body and exclude the `hashed` field.","Collect leaf values, sort them, compute HMAC-SHA256 with the provider callback secret and encode HEX_UPPER.","Compare with X-Signature; correlate invoice_no and dedupe by transaction_id."] |

### Verification steps

1. Read the raw callback body and exclude the `hashed` field.
2. Collect leaf values, sort them, compute HMAC-SHA256 with the provider callback secret and encode HEX_UPPER.
3. Compare with X-Signature; correlate invoice_no and dedupe by transaction_id.

### Reproducible signing profile

```json
{
  "profileId": "PLUTU_CALLBACK_HASH",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_VALUES_HASH",
  "outputEncoding": "HEX_UPPER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "canonicalString": "sorted leaf values of the callback fields hashed with HMAC-SHA256 (hashed field excluded)."
}
```

## Correlation and deduplication

```json
{
  "referenceField": "reference",
  "providerReferenceField": "provider_reference",
  "dedupeKeyField": "event_id",
  "attemptLookup": "our_reference",
  "strategy": "Verify signature and correlation field, resolve the attempt/integration within the same execution plane, then deduplicate before side effects.",
  "mustInquireWhenChannelRequires": true
}
```

## Events

| Event | Description | Wire status | Canonical status |
| :--- | :--- | :--- | :--- |
| `payment.paid` | Payment captured/settled successfully. | SUCCESS | CAPTURED |
| `payment.refunded` | Payment refunded (full or partial). | REFUNDED | REFUNDED |
| `payment.failed` | Payment declined or failed terminally. | DECLINED | DECLINED |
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
| STATEMENT | edfali | `edfali-statement` | NONE_PLUS_INQUIRY | — | 300 | {"SETTLED":"SUCCEEDED","REVERSED":"FAILED"} | true | 200 |
