<!-- GENERATED FILE. Source: provider-contracts/plutu/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — Plutu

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
  "issue": "POST /control/v1/credentials/plutu/issue",
  "rotate": "POST /control/v1/credentials/plutu/rotate",
  "revoke": "POST /control/v1/credentials/plutu/revoke",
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
curl -X POST "/rails/plutu/edfali/verify" \
  -H 'X-API-KEY: <redacted credential>' \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10.50","currency":"LYD","customer_mobile":"0910000001","mobile_number":"0910000001","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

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
  "verificationSteps": [
    "Read the raw request body and extract all leaf values.",
    "Sort and concatenate values, compute HMAC-SHA256 with the provider secret and compare with X-Plutu-Signature in HEX_UPPER.",
    "Correlate reference/trailer and dedupe by event_id."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/v1/credentials/plutu/issue",
  "rotate": "POST /control/v1/credentials/plutu/rotate",
  "revoke": "POST /control/v1/credentials/plutu/revoke",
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
