<!-- GENERATED FILE. Source: provider-contracts/plutu/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# الأخطاء — بلوتو (`plutu`)

تستخدم أخطاء المزوّد غلافاً ثابتاً يحمل رمزاً قابلاً للقراءة الآلية ورسالة بشرية، مع مرجع المزوّد عند توفره. لا تُسجَّل الأسرار أو بيانات العملاء الحساسة داخل الأخطاء.

## غلاف الخطأ

```json
{
  "codeField": "error",
  "aliasCodeField": "error_code",
  "messageField": "message",
  "statusField": "status",
  "successField": "success",
  "actionCodeField": "ActionCode",
  "referenceField": "reference",
  "httpStatuses": [
    200,
    400,
    401,
    403,
    404,
    409,
    429,
    500,
    502,
    503,
    504
  ],
  "notes": "Provider-shaped errors: retryable OTP/terminal declines may be HTTP 200 with status AWAITING_CUSTOMER/FAILED; auth/validation/state errors use 4xx/5xx."
}
```

## كتالوج الأخطاء

| الرمز | حالة HTTP | قابل لإعادة المحاولة | الخطأ المعياري | التصنيف | الوصف |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `INVALID_REQUEST` | 400 | لا | VALIDATION | VALIDATION | فشل التحقق من جسم الطلب أو الاستعلام أو المسار. |
| `AMOUNT_INVALID` | 400 | لا | VALIDATION | VALIDATION | المبلغ غير صالح أو خارج النطاق أو لا يطابق ملف عملة المزوّد. |
| `UNSUPPORTED_CURRENCY` | 400 | لا | VALIDATION | VALIDATION | العملة غير مدعومة في عقد هذا المزوّد. |
| `UNAUTHENTICATED` | 401 | لا | AUTHENTICATION | AUTHENTICATION | بيانات اعتماد المزوّد مفقودة أو غير صالحة. |
| `FORBIDDEN_CREDENTIAL` | 403 | لا | AUTHORIZATION | AUTHORIZATION | بيانات الاعتماد صالحة لكنها تفتقر إلى النطاق المطلوب أو مرتبطة بمستوى/تاجر آخر. |
| `UNKNOWN_GATEWAY` | 404 | لا | NOT_FOUND | LOOKUP | رمز المزوّد أو البوابة غير معروف. |
| `UNKNOWN_RAIL_ENDPOINT` | 404 | لا | NOT_FOUND | LOOKUP | نقطة النهاية غير معروفة لهذا المزوّد. |
| `UNKNOWN_REFERENCE` | 404 | لا | NOT_FOUND | LOOKUP | لا توجد دفعة بالمرجع المقدَّم. |
| `INVALID_STATE` | 409 | لا | INVALID_STATE | STATE | العملية غير صالحة للحالة الحالية لدورة حياة الدفعة. |
| `IDEMPOTENCY_CONFLICT` | 409 | لا | IDEMPOTENCY_CONFLICT | IDEMPOTENCY | أُعيد استخدام مفتاح Idempotency مع جسم طلب مختلف. |
| `WEBHOOK_URL_NOT_ALLOWED` | 400 | لا | VALIDATION | VALIDATION | مضيف عنوان URL للويب هوك ليس ضمن قائمة العناوين المسموحة. |
| `INVALID_OTP` | 200 | نعم | RETRYABLE_OTP | RETRYABLE_OTP | رمز التحقق غير صحيح؛ تعود المحاولة إلى AWAITING_CUSTOMER ما دامت المحاولات متاحة. |
| `WRONG_OTP` | 200 | نعم | RETRYABLE_OTP | RETRYABLE_OTP | اسم بديل لرمز التحقق غير الصحيح. |
| `OTP_ATTEMPTS_EXCEEDED` | 409 | لا | TERMINAL_DECLINE | TERMINAL_DECLINE | تم بلوغ الحد الأقصى لمحاولات رمز التحقق؛ رُفضت الدفعة. |
| `INSUFFICIENT_FUNDS` | 200 | لا | TERMINAL_DECLINE | TERMINAL_DECLINE | رصيد حساب العميل التجريبي غير كافٍ. |
| `LIMIT_EXCEEDED` | 200 | لا | LIMIT_EXCEEDED | LIMIT_EXCEEDED | تم تجاوز الحد اليومي المحاكى للعميل. |
| `ACCOUNT_FROZEN` | 200 | لا | TERMINAL_DECLINE | TERMINAL_DECLINE | حساب العميل التجريبي مجمّد. |
| `ACCOUNT_EXPIRED` | 200 | لا | TERMINAL_DECLINE | TERMINAL_DECLINE | حساب أو وسيلة العميل التجريبي منتهية الصلاحية. |
| `ACCOUNT_BLOCKED` | 200 | لا | TERMINAL_DECLINE | TERMINAL_DECLINE | حساب العميل التجريبي محظور. |
| `NOT_REFUNDABLE` | 409 | لا | INVALID_STATE | STATE | الدفعة غير محصّلة/مسوّاة ولا يمكن ردّها. |
| `REFUND_EXCEEDS_CAPTURED_AMOUNT` | 409 | لا | INVALID_STATE | STATE | مجموع المبالغ المستردّة سيتجاوز المبلغ المحصّل. |
| `CAPTURE_EXCEEDS_AVAILABLE` | 409 | لا | INVALID_STATE | STATE | مبلغ الحجز/التحصيل يتجاوز المبلغ المتبقي المحجوز أو المصرّح به. |
| `CAPTURE_HOLD_NOT_ACTIVE` | 409 | لا | INVALID_STATE | STATE | الحجز مُحرَّر أو منتهي أو غير مفتوح ولا يمكن تحصيله. |
| `RATE_LIMITED` | 429 | نعم | RATE_LIMITED | TRANSIENT | تم تجاوز حد المعدل للمزوّد أو المحاكي. |
| `GATEWAY_FAULT` | 503 | نعم | GATEWAY_FAULT | GATEWAY_FAULT | عطل أو انقطاع محاكى في بوابة المزوّد. |
| `TIMEOUT` | 504 | نعم | GATEWAY_FAULT | GATEWAY_FAULT | مهلة أو تعليق محاكى في المزوّد. |
| `IDEMPOTENCY_IN_PROGRESS` | 409 | نعم | IDEMPOTENCY_IN_PROGRESS | IDEMPOTENCY | طلب بالمفتاح نفسه ما زال قيد التنفيذ؛ أعد المحاولة بعد اكتماله. |
| `OTP_REQUIRED` | 400 | لا | VALIDATION | VALIDATION | رمز التحقق مطلوب لتأكيد هذه العملية (OTP_PULL أو HYBRID). |
| `INVALID_WINDOW` | 400 | لا | VALIDATION | VALIDATION | نافذة كشف الحساب من/إلى غير صالحة أو تاريخ البداية بعد النهاية. |

## خرائط أخطاء نقاط النهاية

| نقطة النهاية | رموز الأخطاء |
| :--- | :--- |
| `initiate_edfali` | `INVALID_REQUEST`, `AMOUNT_INVALID`, `UNSUPPORTED_CURRENCY`, `UNAUTHENTICATED`, `FORBIDDEN_CREDENTIAL`, `INSUFFICIENT_FUNDS`, `LIMIT_EXCEEDED`, `ACCOUNT_FROZEN`, `ACCOUNT_EXPIRED`, `ACCOUNT_BLOCKED`, `WEBHOOK_URL_NOT_ALLOWED`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `submit_edfali` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_OTP`, `WRONG_OTP`, `OTP_ATTEMPTS_EXCEEDED`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT`, `OTP_REQUIRED` |
| `initiate_sadad` | `INVALID_REQUEST`, `AMOUNT_INVALID`, `UNSUPPORTED_CURRENCY`, `UNAUTHENTICATED`, `FORBIDDEN_CREDENTIAL`, `INSUFFICIENT_FUNDS`, `LIMIT_EXCEEDED`, `ACCOUNT_FROZEN`, `ACCOUNT_EXPIRED`, `ACCOUNT_BLOCKED`, `WEBHOOK_URL_NOT_ALLOWED`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `submit_sadad` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_OTP`, `WRONG_OTP`, `OTP_ATTEMPTS_EXCEEDED`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT`, `OTP_REQUIRED` |
| `initiate_redirect` | `INVALID_REQUEST`, `AMOUNT_INVALID`, `UNSUPPORTED_CURRENCY`, `UNAUTHENTICATED`, `FORBIDDEN_CREDENTIAL`, `INSUFFICIENT_FUNDS`, `LIMIT_EXCEEDED`, `ACCOUNT_FROZEN`, `ACCOUNT_EXPIRED`, `ACCOUNT_BLOCKED`, `WEBHOOK_URL_NOT_ALLOWED`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `verify` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `credential_check` | `UNAUTHENTICATED`, `FORBIDDEN_CREDENTIAL`, `RATE_LIMITED`, `GATEWAY_FAULT`, `TIMEOUT` |
| `pre_initiate` | `INVALID_REQUEST`, `AMOUNT_INVALID`, `UNSUPPORTED_CURRENCY`, `UNAUTHENTICATED`, `RATE_LIMITED`, `GATEWAY_FAULT` |
| `cancel` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT` |
| `void` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT` |
| `capture` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_STATE`, `CAPTURE_EXCEEDS_AVAILABLE`, `CAPTURE_HOLD_NOT_ACTIVE`, `GATEWAY_FAULT` |
| `refund` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `NOT_REFUNDABLE`, `INVALID_STATE`, `REFUND_EXCEEDS_CAPTURED_AMOUNT`, `GATEWAY_FAULT`, `TIMEOUT` |
| `reversal` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `UNKNOWN_REFERENCE`, `INVALID_STATE`, `GATEWAY_FAULT`, `TIMEOUT` |
| `statement` | `INVALID_REQUEST`, `UNAUTHENTICATED`, `RATE_LIMITED`, `GATEWAY_FAULT`, `INVALID_WINDOW` |

تُربط أخطاء المزوّد بالأخطاء المعيارية وفق قواعد الحالة في [دورة الحياة](../lifecycle.md). أخطاء OTP القابلة لإعادة المحاولة لا تفتح قاطع الدائرة، بينما الرفض النهائي وأعطال البوابة تفتحه.

## الروابط

- العربية: [نظرة عامة](plutu/v1/ar/README.md) · [البدء السريع](plutu/v1/ar/getting-started.md) · [المصادقة](plutu/v1/ar/authentication.md) · [الأخطاء](plutu/v1/ar/errors.md)
- الإنجليزية: [Errors](../errors.md) · [Authentication](authentication.md)
