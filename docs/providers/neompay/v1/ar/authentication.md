<!-- GENERATED FILE. Source: provider-contracts/neompay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — نيوم باي (`neompay`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `mutual_tls` — `MUTUAL_TLS`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.client_certificate`
- الوصف: Mutual TLS client-certificate authentication. The emulator pins the SHA-256 fingerprint of the presented client certificate to the issued credential (a per-issuance self-signed certificate); it does not validate an external CA chain. Authentication runs before any state mutation.

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| — | — | — |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `client_certificate` | string | نعم | PEM client certificate issued by the provider. |
| `private_key` | string | نعم | PEM private key matching the client certificate. |

### المصادقة المتبادلة mTLS



```json
{
  "required": true,
  "tlsVersion": "TLS1.3",
  "clientCertificateField": "client_certificate",
  "privateKeyField": "private_key",
  "trustedCa": "pinned per-credential SHA-256 certificate fingerprint (no external CA chain validation)",
  "rejectUnknownCa": true
}
```

### سياسة التدوير



```json
{
  "issue": "POST /control/credentials",
  "rotate": "POST /control/credentials/{credentialId}/rotate",
  "revoke": "POST /control/credentials/{credentialId}/revoke",
  "scopes": [
    "provider:pay",
    "provider:refund",
    "provider:status"
  ],
  "notes": "Each credential issuance generates a fresh self-signed client certificate and private key returned once; only the certificate SHA-256 fingerprint is stored and pinned. Rotating issues a new certificate pair and overlap metadata while the revoked credential's fingerprint is no longer accepted after rotation overlap."
}
```

## إصدار الاعتماد وتدويره وإلغاؤه

- الإصدار: `POST /control/credentials`
- التدوير: `POST /control/credentials/{credentialId}/rotate` — يُبطل الاعتماد القديم بعد فترة تداخل قصيرة.
- الإلغاء: `POST /control/credentials/{credentialId}/revoke`

تُخزَّن الأسرار مجزّأة/مُجزّأة تجزئة أحادية الاتجاه فقط، ولا تُسجَّل قيم الأسرار الخام في السجلات.

## التحقق من الويب هوك الوارد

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

## الروابط

- العربية: [نظرة عامة](neompay/v1/ar/README.md) · [البدء السريع](neompay/v1/ar/getting-started.md) · [المصادقة](neompay/v1/ar/authentication.md) · [الأخطاء](neompay/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
