<!-- GENERATED FILE. Source: provider-contracts/numo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — Numo Pay

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped `401` or `403` error and have no side effects.

## Profiles

### api_key — API_KEY

- **Profile:** `api_key`
- **Type:** `API_KEY` (HEADER)
- **Required:** Yes
- **Credential reference:** `CREDENTIAL.secret_key`
- **Description:** Static API key supplied in the X-API-KEY header. Every request is authenticated before any state mutation.

**Headers**

| Header | Format | Description |
| :--- | :--- | :--- |
| `X-API-KEY` | `<apiKey>` | Provider authentication header X-API-KEY. |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `api_key` | string | Yes | Provider API key. |
| `api_secret` | string | Yes | Optional provider secret used for signed requests. |

**Rotation policy**

```json
{
  "issue": "POST /control/v1/credentials/numo_pay/issue",
  "rotate": "POST /control/v1/credentials/numo_pay/rotate",
  "revoke": "POST /control/v1/credentials/numo_pay/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Credentials are scoped per provider, provider environment, execution plane and simulated merchant."
}
```

## Request example

```bash
curl -X POST "/rails/numo_pay/request" \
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
  "issue": "POST /control/v1/credentials/numo_pay/issue",
  "rotate": "POST /control/v1/credentials/numo_pay/rotate",
  "revoke": "POST /control/v1/credentials/numo_pay/revoke",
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
