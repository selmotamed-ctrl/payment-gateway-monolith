<!-- GENERATED FILE. Source: provider-contracts/mobicash/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — موبي كاش (`mobicash`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `bearer_token` — `PERMANENT_TOKEN`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.access_token`
- الوصف: Permanent bearer token presented in the Authorization header (with optional secondary API key header).

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| `Authorization` | `Bearer <access_token>` | Provider authentication header Authorization. |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `access_token` | string | نعم | Permanent provider access token. |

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
  "notes": "Tokens are write-only in portal responses and bound to the credential set's provider environment."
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

## الروابط

- العربية: [نظرة عامة](mobicash/v1/ar/README.md) · [البدء السريع](mobicash/v1/ar/getting-started.md) · [المصادقة](mobicash/v1/ar/authentication.md) · [الأخطاء](mobicash/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
