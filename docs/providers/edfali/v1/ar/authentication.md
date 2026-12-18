<!-- GENERATED FILE. Source: provider-contracts/edfali/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — إدفالي (`edfali`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `api_key` — `API_KEY`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.secret_key`
- الوصف: API key authentication (X-API-KEY). Applied on every request before any state mutation.

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| `X-API-KEY` | `<apiKey>` | Provider authentication header X-API-KEY. |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `api_key` | string | نعم | Provider API key. |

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
  "profileId": "PLUTU_CALLBACK_HASH",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "SORTED_VALUES_HASH",
  "outputEncoding": "HEX_UPPER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Signature",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "verificationSteps": [
    "Read the raw callback body and exclude the `hashed` field.",
    "Collect leaf values, sort them, compute HMAC-SHA256 with the provider callback secret and encode HEX_UPPER.",
    "Compare with X-Signature; correlate invoice_no and dedupe by transaction_id."
  ]
}
```

## الروابط

- العربية: [نظرة عامة](edfali/v1/ar/README.md) · [البدء السريع](edfali/v1/ar/getting-started.md) · [المصادقة](edfali/v1/ar/authentication.md) · [الأخطاء](edfali/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
