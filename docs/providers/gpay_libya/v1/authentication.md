<!-- GENERATED FILE. Source: provider-contracts/gpay_libya/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — GPay Libya

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped `401` or `403` error and have no side effects.

## Profiles

### request_signature — REQUEST_SIGNATURE

- **Profile:** `request_signature`
- **Type:** `REQUEST_SIGNATURE` (HEADER)
- **Required:** Yes
- **Credential reference:** `CREDENTIAL.secret_key`
- **Description:** Signed provider request: API key header, Unix timestamp and HMAC-SHA256 signature over canonicalized request fields.

**Headers**

| Header | Format | Description |
| :--- | :--- | :--- |
| `X-API-KEY` | `<apiKey>` | Provider authentication header X-API-KEY. |
| `X-Timestamp` | `<unix-seconds>` | Provider authentication header X-Timestamp. |
| `X-Signature` | `<hex-hmac-sha256>` | Provider authentication header X-Signature. |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `api_key` | string | Yes | Provider API key identifier (X-API-KEY). |
| `secret_key` | string | Yes | HMAC signing secret. |

**Request signature**

```json
{
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_KEY_VALUE_AMP",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": "X-Timestamp",
  "canonicalTemplate": "sorted key=value pairs joined by '&'",
  "timestampToleranceSeconds": 300
}
```

**Rotation policy**

```json
{
  "issue": "POST /control/v1/credentials/gpay_libya/issue",
  "rotate": "POST /control/v1/credentials/gpay_libya/rotate",
  "revoke": "POST /control/v1/credentials/gpay_libya/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Rotate signing secret without downtime; old secret remains valid for the overlap window."
}
```

## Request example

```bash
curl -X POST "/rails/gpay_libya/request" \
  -H 'X-API-KEY: <redacted credential>' \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10.50","currency":"LYD","customer_mobile":"0910000001","wallet_id":"WALLET-DEMO-001","subMode":"OTP_PULL","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

```json
{
  "profileId": "WEBHOOK_HMAC_SHA256",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_KEY_VALUE_AMP",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": null,
  "timestampToleranceSeconds": 300,
  "verificationSteps": [
    "Read the raw request body and headers.",
    "Compute HMAC-SHA256 over sorted key=value pairs and compare with X-Signature in constant time.",
    "Correlate the attempt reference and deduplicate by event_id; for IP-allowlist channels also reject untrusted peers."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/v1/credentials/gpay_libya/issue",
  "rotate": "POST /control/v1/credentials/gpay_libya/rotate",
  "revoke": "POST /control/v1/credentials/gpay_libya/revoke",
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
