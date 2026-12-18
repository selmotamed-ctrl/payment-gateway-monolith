<!-- GENERATED FILE. Source: provider-contracts/mpgs/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# المصادقة — MPGS (فيزا وماستركارد) (`mpgs`)

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ `401` أو `403` دون أي أثر جانبي.

## ملفات المصادقة

## الملف `basic_auth` — `BASIC`

- مطلوب: نعم
- مكان التطبيق: `HEADER`
- مرجع الاعتماد: `CREDENTIAL.password`
- الوصف: HTTP Basic authentication; credentials are verified before request processing and never logged.

### الترويسات

| الترويسة | الصيغة | الوصف |
| :--- | :--- | :--- |
| `Authorization` | `Basic <base64(username:password)>` | Provider authentication header Authorization. |

### حقول الاعتماد

| الحقل | النوع | حساس | الوصف |
| :--- | :--- | :--- | :--- |
| `username` | string | لا | Provider API username. |
| `password` | string | نعم | Provider API password. |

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
  "notes": "Passwords are sealed at rest and redacted from all logs and portal responses."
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
  "profileId": "MPGS_NOTIFICATION_VERIFY",
  "algorithm": "HMAC_SHA256",
  "canonicalizationMode": "RAW_BODY",
  "outputEncoding": "HEX_LOWER",
  "secretEncoding": "UTF8",
  "signatureHeader": "X-Notification-Secret",
  "timestampHeader": null,
  "timestampToleranceSeconds": 0,
  "verificationSteps": [
    "Read the raw request body.",
    "Compute HMAC-SHA256(NotificationSecret, rawBody) as HEX_LOWER and compare with X-Notification-Secret.",
    "Correlate order.id and dedupe by eventId; perform order inquiry when must_inquire is set."
  ]
}
```

## الروابط

- العربية: [نظرة عامة](mpgs/v1/ar/README.md) · [البدء السريع](mpgs/v1/ar/getting-started.md) · [المصادقة](mpgs/v1/ar/authentication.md) · [الأخطاء](mpgs/v1/ar/errors.md)
- الإنجليزية: [Authentication](../authentication.md) · [Endpoints](../endpoints.md)
