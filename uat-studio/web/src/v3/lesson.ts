import { arabicLessons } from "../../../catalog/content/ar/index.ts";
import { chaptersAr, stepTitlesAr } from "../../../catalog/content/ar/path.ts";
import { getStepContent } from "../../../catalog/content/index.ts";
import type { ChapterMeta, StepMeta } from "../../../catalog/types.ts";
import { getLocale, type Locale } from "./i18n.ts";

export function chapterCopy(chapter: ChapterMeta, locale = getLocale()) {
  const copy = locale === "ar" && chaptersAr[chapter.id];
  return copy ? { title: copy[0], question: copy[1] } : chapter;
}

export function stepTitle(step: StepMeta, locale = getLocale()) {
  return locale === "ar" ? stepTitlesAr[step.id] ?? step.title : step.title;
}

export function lessonFor(id: string, locale: Locale = getLocale()) {
  const source = getStepContent(id);
  const copy = locale === "ar" && arabicLessons[id];
  if (!source || !copy) return { lang: "en", content: source };
  return {
    lang: "ar",
    content: {
      ...source,
      ...copy,
      dataLabGuidance: copy.dataLabGuidance ?? (source.optionalDataLab.length
        ? "مختبر البيانات اختياري. يفتح الاختصار الإجراء المحدّد دون تشغيله. شغّل الفحص المسبق وعالج أي إخفاق قبل المتابعة. بعد النجاح اكتب عبارة التأكيد كما تظهر حرفياً ثم اضغط **تشغيل الإجراء** وراجع النتيجة. يعوّض الاختصار خطوة الإعداد المقابلة فقط. نفّذ الاختبار وتحقّق من النتيجة بنفسك. عند فشل التنفيذ راجع إرشادات معالجة الأخطاء أدناه."
        : undefined),
      optionalDataLab: source.optionalDataLab.map(ref => ({ ...ref, ...copy.shortcuts?.[ref.actionId] })),
      checks: source.checks.map(check => ({ ...check, ...copy.checks[check.id] })),
      confirmations: source.confirmations.map(item => ({ ...item, label: copy.confirmations[item.id] })),
    },
  };
}
