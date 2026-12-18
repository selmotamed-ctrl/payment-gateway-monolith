<!-- GENERATED FILE. Source: provider-contracts/evo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — Evo Pay

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped `401` or `403` error and have no side effects.

## Profiles

### api_key — API_KEY

- **Profile:** `api_key`
- **Type:** `API_KEY` (HEADER)
- **Required:** Yes
- **Credential reference:** `CREDENTIAL.secret_key`
- **Description:** API key authentication (X-API-KEY). Applied on every request before any state mutation.

**Headers**

| Header | Format | Description |
| :--- | :--- | :--- |
| `X-API-KEY` | `<apiKey>` | Provider authentication header X-API-KEY. |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `api_key` | string | Yes | Provider API key. |
| `signing_private_key` | string | Yes | RSA private key used for request signing. |

**Request signature**

```json
{
  "algorithm": "RSA_SHA256",
  "canonicalizationMode": "JSON_CANONICAL",
  "outputEncoding": "BASE64",
  "signatureHeader": "X-Signature",
  "secretEncoding": "PEM",
  "canonicalTemplate": "JSON_CANONICAL of request body",
  "timestampToleranceSeconds": 300
}
```

**Rotation policy**

```json
{
  "issue": "POST /control/v1/credentials/evo_pay/issue",
  "rotate": "POST /control/v1/credentials/evo_pay/rotate",
  "revoke": "POST /control/v1/credentials/evo_pay/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Credentials are bound to the provider environment and execution plane; secrets are redacted from logs."
}
```

## Request example

```bash
curl -X POST "/rails/evo_pay/Payment" \
  -H 'X-API-KEY: <redacted credential>' \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10.50","currency":"LYD","wallet_account_id":"WALLET-DEMO-001","subMode":"REDIRECT","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

```json
{
  "profileId": "EVO_PAY_SIGNATURE",
  "algorithm": "RSA_SHA256",
  "canonicalizationMode": "JSON_CANONICAL",
  "outputEncoding": "BASE64",
  "secretEncoding": "PEM",
  "signatureHeader": "X-Signature",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "verificationSteps": [
    "Read the raw request body without re-serializing it.",
    "Verify X-Signature with the provider's RSA public key using RSA-SHA256/PKCS#1 v1.5.",
    "Correlate merchantTransInfo.merchantTransID to the attempt/merchant reference and dedupe by eventId."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/v1/credentials/evo_pay/issue",
  "rotate": "POST /control/v1/credentials/evo_pay/rotate",
  "revoke": "POST /control/v1/credentials/evo_pay/revoke",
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
