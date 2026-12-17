<!-- GENERATED FILE. Source: provider-contracts/moamalat/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Webhooks — Moamalat NPG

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
  "provider_reference": "FK-MOAMALAT-DEMO-0001",
  "transaction_id": "FK-MOAMALAT-DEMO-0001",
  "network_reference": "NET-DEMO-0001",
  "amount": "10.5000",
  "currency": "LYD",
  "status": "ActionCode=00",
  "env": "SANDBOX",
  "environment": "SANDBOX"
}
```

## Signing

| Property | Value |
| :--- | :--- |
| `profileId` | MOAMALAT_INBOUND_VERIFY |
| `algorithm` | HMAC_SHA256 |
| `canonicalizationMode` | SORTED_KEY_VALUE_AMP |
| `outputEncoding` | HEX_LOWER |
| `secretEncoding` | UTF8 |
| `signatureHeader` | X-Signature |
| `timestampHeader` | timestamp |
| `timestampToleranceSeconds` | 300 |
| `canonicalString` | sorted key=value pairs joined with '&' |
| `verificationSteps` | ["Read the timestamp field/header and reject requests outside tolerance.","Recompute sorted key=value pairs from the signed fields and HMAC-SHA256 with the webhook secret.","Compare as HEX_LOWER in constant time with X-Signature; correlate MerchantReference and dedupe by TransactionId."] |

### Verification steps

1. Read the timestamp field/header and reject requests outside tolerance.
2. Recompute sorted key=value pairs from the signed fields and HMAC-SHA256 with the webhook secret.
3. Compare as HEX_LOWER in constant time with X-Signature; correlate MerchantReference and dedupe by TransactionId.

### Reproducible signing profile

```json
{
  "profileId": "MOAMALAT_INBOUND_VERIFY",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_KEY_VALUE_AMP",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": "timestamp",
  "timestampToleranceSeconds": 300,
  "canonicalString": "sorted key=value pairs joined with '&'"
}
```

## Correlation and deduplication

```json
{
  "referenceField": "reference",
  "providerReferenceField": "TransactionId",
  "dedupeKeyField": "TransactionId",
  "attemptLookup": "our_reference",
  "strategy": "Verify signature and correlation field, resolve the attempt/integration within the same execution plane, then deduplicate before side effects.",
  "mustInquireWhenChannelRequires": true
}
```

## Events

| Event | Description | Wire status | Canonical status |
| :--- | :--- | :--- | :--- |
| `payment.paid` | Payment captured/settled successfully. | ActionCode=00 | CAPTURED |
| `payment.refunded` | Payment refunded (full or partial). | REFUNDED | REFUNDED |
| `payment.failed` | Payment declined or failed terminally. | ActionCode=99 | DECLINED |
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
| WEBHOOK | moamalat_card | `moamalat-webhook` | HMAC_BODY | X-Signature | 300 | {"99":"FAILED","00":"SUCCEEDED"} | true | 200 |
| BROWSER_CALLBACK | moamalat_card | `moamalat-browser-callback` | NONE_PLUS_INQUIRY | — | 300 | {"completed":"VERIFYING"} | true | 200 |
| POLL | moamalat_card | `moamalat-poll` | NONE_PLUS_INQUIRY | — | 300 | {} | true | 200 |
