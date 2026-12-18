<!-- GENERATED FILE. Source: provider-contracts/cbl_lypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# البدء السريع — لاي باي (`cbl_lypay`)

يشرح هذا الدليل كيف تتصل بمحاكي **لاي باي** وتنفّذ أول عملية دفع تجريبية. يعمل المحاكي ضمن مسارين: مسار المحاكي التاريخي `/rails/cbl_lypay` ومسار العقد المُصدَّر `/providers/cbl_lypay/v1`.

## 1. تجهيز بيانات الاعتماد

أنشئ بيانات اعتماد للمزوّد في المستوى المطلوب (SANDBOX أو LIVE) عبر واجهة التحكم:

- الإصدار: `POST /control/credentials`
- التدوير: `POST /control/credentials/{credentialId}/rotate`
- الإلغاء: `POST /control/credentials/{credentialId}/revoke`

ملفات الاعتماد المطلوبة لهذا المزوّد: `client_id`, `client_secret`.
نمط المصادقة الأساسي: `TOKEN_ENDPOINT` (Short-lived OAuth2 bearer token obtained from the provider token endpoint; requests with missing/expired tokens are refused before side effects.).

## 2. بدء الدفعة

- المسار: `POST /rails/cbl_lypay/api/v1/payments/funds-transfers`
- العملة الافتراضية: `LYD`
- نمط التحصيل الافتراضي: `QR_DISPLAY`

مثال جسم طلب:

```json
{
  "reference": "REF-DEMO-001",
  "amount": "10.500",
  "currency": "LYD",
  "customer_alias": "demo-customer",
  "subMode": "PUSH_APPROVAL",
  "return_url": "https://merchant.example/return",
  "cancel_url": "https://merchant.example/cancel",
  "webhook_url": "https://merchant.example/webhooks/payments"
}
```

## 3. المتابعة والتأكيد

- أنشئ/تحقق من الدفعة عبر نقطة النهاية المقابلة (انظر [نقاط النهاية](../endpoints.md) و[دورة الحياة](../lifecycle.md)).
- لا يُقبل تغيير المبلغ أو العملة بعد البدء؛ المبلغ يأتي من طلب البدء.
- استخدم رمز التحقق أو الموافقة حسب نمط التحصيل: `QR_DISPLAY`, `PUSH_APPROVAL`.
- تحقق من الحالة عبر نقطة `GET /status/{reference}` أو ما يعادلها لدى المزوّد.

## 4. الاختبارات والبيانات التجريبية

- الحسابات التجريبية وأنماط الفشل في [الاختبار](../testing.md).
- قيم OTP السحرية: `000000`, `0000`, `999999`, `500500`.
- الأخطاء الشائعة ومعانيها في [الأخطاء](errors.md).

## روابط عربية وإنجليزية

- العربية: [نظرة عامة](cbl_lypay/v1/ar/README.md) · [البدء السريع](cbl_lypay/v1/ar/getting-started.md) · [المصادقة](cbl_lypay/v1/ar/authentication.md) · [الأخطاء](cbl_lypay/v1/ar/errors.md)
- الإنجليزية: [README](../README.md) · [Endpoints](../endpoints.md) · [Authentication](authentication.md)
