<!-- GENERATED FILE. Source: provider-contracts/moamalat/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — Moamalat NPG

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped `401` or `403` error and have no side effects.

## Profiles

### request_signature — REQUEST_SIGNATURE

- **Profile:** `request_signature`
- **Type:** `REQUEST_SIGNATURE` (HEADER)
- **Required:** Yes
- **Credential reference:** `CREDENTIAL.MerchantSecretKey`
- **Description:** Request-signature authentication: merchant identifier, timestamp and HMAC-SHA256 signature over the canonical request fields.

**Headers**

| Header | Format | Description |
| :--- | :--- | :--- |
| `X-MID` | `<merchant-id>` | Provider authentication header X-MID. |
| `X-Timestamp` | `<unix-seconds>` | Provider authentication header X-Timestamp. |
| `X-SecureHash` | `<hex-hmac-sha256>` | Provider authentication header X-SecureHash. |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `merchant_id` | string | No | Merchant/terminal identifier header. |
| `secret_key` | string | Yes | HMAC signing secret (hex-encoded where the provider profile requires it). |
| `secret_encoding` | string | No | Secret key encoding (HEX). |

**Request signature**

```json
{
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_KEY_VALUE_AMP",
  "outputEncoding": "HEX_UPPER",
  "secretEncoding": "HEX",
  "signatureHeader": "X-SecureHash",
  "timestampHeader": "X-Timestamp",
  "includedFields": [
    "Amount",
    "DateTimeLocalTrxn",
    "MerchantId",
    "MerchantReference",
    "TerminalId"
  ],
  "canonicalTemplate": "sorted key=value pairs joined by '&'",
  "timestampToleranceSeconds": 300
}
```

**Rotation policy**

```json
{
  "issue": "POST /control/v1/credentials/moamalat/issue",
  "rotate": "POST /control/v1/credentials/moamalat/rotate",
  "revoke": "POST /control/v1/credentials/moamalat/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Signature secrets rotate with an overlap window; timestamps outside the tolerance are rejected."
}
```

## Request example

```bash
curl -X POST "/rails/moamalat/sessions" \
  -H 'X-MID: <redacted credential>' \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10500","currency":"LYD","subMode":"REDIRECT","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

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
  "verificationSteps": [
    "Read the timestamp field/header and reject requests outside tolerance.",
    "Recompute sorted key=value pairs from the signed fields and HMAC-SHA256 with the webhook secret.",
    "Compare as HEX_LOWER in constant time with X-Signature; correlate MerchantReference and dedupe by TransactionId."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/v1/credentials/moamalat/issue",
  "rotate": "POST /control/v1/credentials/moamalat/rotate",
  "revoke": "POST /control/v1/credentials/moamalat/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "overlapSeconds": 3600,
  "note": "Credentials are scoped per provider source/environment, execution plane and simulated merchant; secrets are sealed and never returned by read APIs."
}
```

Credentials are issued, rotated and revoked through the Fake Rails control plane and bound to the provider source, provider environment, execution plane and simulated merchant. Secrets are write-only in portal responses and are redacted from logs.
