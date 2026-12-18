<!-- GENERATED FILE. Source: provider-contracts/tlync/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — تي لينك (`tlync`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `api_key` — `API_KEY`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.secret_key`
- الوصف: API key authentication (X-Store-Token, X-Store-Id). Applied on every request before any state mutation.

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| `X-Store-Token` | `<apiKey>` | Provider authentication header X-Store-Token. |
| `X-Store-Id` | `<store-id>` | Provider authentication header X-Store-Id. |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `api_key` | string | نعم | Provider API key. |
| `store_id` | string | لا | Store identifier sent in the secondary header. |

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
  "notes": "Credentials are bound to the provider environment and execution plane; secrets are redacted from logs."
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

- العربية: [نظرة عامة](tlync/v1/ar/README.md) · [البدء السريع](tlync/v1/ar/getting-started.md) · [المصادقة](tlync/v1/ar/authentication.md) · [الأخطاء](tlync/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
