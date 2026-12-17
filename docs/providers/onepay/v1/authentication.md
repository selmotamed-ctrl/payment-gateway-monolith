<!-- GENERATED FILE. Source: provider-contracts/onepay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Authentication — OnePay

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped `401` or `403` error and have no side effects.

## Profiles

### mutual_tls — MUTUAL_TLS

- **Profile:** `mutual_tls`
- **Type:** `MUTUAL_TLS` (HEADER)
- **Required:** Yes
- **Credential reference:** `CREDENTIAL.client_certificate`
- **Description:** Mutual TLS client-certificate authentication. The emulator validates the certificate chain and subject before any state mutation.

**Headers**

| Header | Format | Description |
| :--- | :--- | :--- |
| — | — | — |

**Credential fields**

| Field | Type | Sensitive | Description |
| :--- | :--- | :--- | :--- |
| `client_certificate` | string | Yes | PEM client certificate issued by the provider. |
| `private_key` | string | Yes | PEM private key matching the client certificate. |

**Mutual TLS**

```json
{
  "required": true,
  "tlsVersion": "TLS1.3",
  "clientCertificateField": "client_certificate",
  "privateKeyField": "private_key",
  "trustedCa": "provider internal CA",
  "rejectUnknownCa": true
}
```

**Rotation policy**

```json
{
  "issue": "POST /control/v1/credentials/onepay/issue",
  "rotate": "POST /control/v1/credentials/onepay/rotate",
  "revoke": "POST /control/v1/credentials/onepay/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Client certificates and private keys are sealed at rest, delivered only through credentials, and rotated with an overlap window."
}
```

## Request example

```bash
curl -X POST "/rails/onepay/payment" \
  -H 'Content-Type: application/json' \
  -d '{"reference":"REF-DEMO-001","amount":"10.50","currency":"LYD","card_number":"0915000001","customer_mobile":"0910000001","subMode":"OTP_PULL","return_url":"https://merchant.example/return","cancel_url":"https://merchant.example/cancel","webhook_url":"https://merchant.example/webhooks/payments"}'
```

## Inbound webhook verification

```json
{
  "profileId": "DPAY_WEBHOOK_VERIFY",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "TIMESTAMP_DOT_RAW_BODY",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": "timestamp",
  "timestampToleranceSeconds": 0,
  "verificationSteps": [
    "Read the raw request body and signing headers without re-serializing the body.",
    "Verify HMAC_SHA256 using TIMESTAMP_DOT_RAW_BODY (HEX_LOWER).",
    "Correlate the provider reference and deduplicate using the channel dedupe key before side effects."
  ]
}
```

Webhook signing details are documented in [Webhooks](webhooks.md).

## Credential lifecycle

```json
{
  "issue": "POST /control/v1/credentials/onepay/issue",
  "rotate": "POST /control/v1/credentials/onepay/rotate",
  "revoke": "POST /control/v1/credentials/onepay/revoke",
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
