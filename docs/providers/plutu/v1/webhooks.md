<!-- GENERATED FILE. Source: provider-contracts/plutu/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Webhooks — Plutu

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
  "provider_reference": "FK-PLUTU-DEMO-0001",
  "transaction_id": "FK-PLUTU-DEMO-0001",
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
| `profileId` | PLUTU_SPLIT_HASH |
| `algorithm` | HMAC_SHA256 |
| `canonicalizationMode` | SORTED_VALUES_HASH |
| `outputEncoding` | HEX_UPPER |
| `secretEncoding` | UTF8 |
| `signatureHeader` | X-Plutu-Signature |
| `timestampHeader` | — |
| `timestampToleranceSeconds` | 0 |
| `canonicalString` | Sorted object values concatenated (see crypto engine SORTED_VALUES_HASH). |
| `verificationSteps` | ["Read the raw request body and extract all leaf values.","Sort and concatenate values, compute HMAC-SHA256 with the provider secret and compare with X-Plutu-Signature in HEX_UPPER.","Correlate reference/trailer and dedupe by event_id."] |

### Verification steps

1. Read the raw request body and extract all leaf values.
2. Sort and concatenate values, compute HMAC-SHA256 with the provider secret and compare with X-Plutu-Signature in HEX_UPPER.
3. Correlate reference/trailer and dedupe by event_id.

### Reproducible signing profile

```json
{
  "profileId": "PLUTU_SPLIT_HASH",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_VALUES_HASH",
  "outputEncoding": "HEX_UPPER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Plutu-Signature",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "canonicalString": "Sorted object values concatenated (see crypto engine SORTED_VALUES_HASH)."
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
| WEBHOOK | plutu | `plutu-webhook` | HMAC_BODY | X-Plutu-Signature | 0 | {"PAID":"SUCCEEDED","FAILED":"FAILED","PENDING":"VERIFYING"} | true | 200 |
| STATEMENT | plutu | `plutu-statement` | NONE_PLUS_INQUIRY | — | 300 | {"SETTLED":"SUCCEEDED"} | true | 200 |
