import { afterEach, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import {
  A13_ACTIONS,
  A13_PAGE,
  A13_PREDICTION,
  AREAS,
  CASE_A_ACTIONS,
  CASE_A_PREDICTION,
  CASE_A_PREP,
  CASE_B_ACTIONS,
  CASE_B_PREDICTION,
  CASE_B_PREP,
  CHROME_AR,
  CHROME_EN,
  DATA_LAB_ACTIONS,
  DATA_LAB_COPY,
  HELP_CONTENT,
  HOME_CONTENT,
  HOME_PROMISES,
  HOME_WALL_CARDS,
  NOTES_CONTENT,
  PREDICTIONS,
  RECIPES,
  SCREENS,
  STATES_CONTENT,
  STEPS_METADATA,
  TERMS,
  VERIFIER_SPECS,
} from "../catalog/l5/index.ts";
import {
  LOCALE_STORAGE_KEY,
  applyDocumentLocale,
  getLocale,
  setLocale,
  t,
} from "../web/src/i18n.ts";

const repoRoot = resolve(import.meta.dir, "../..");

class MemoryStorage {
  private readonly values = new Map<string, string>();
  getItem(key: string): string | null {
    return this.values.has(key) ? (this.values.get(key) as string) : null;
  }
  setItem(key: string, value: string): void {
    this.values.set(key, value);
  }
}

const stubNames = ["localStorage", "document", "window", "location"] as const;

function stub(name: (typeof stubNames)[number], value: unknown): void {
  Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });
}

afterEach(() => {
  for (const name of stubNames) {
    Reflect.deleteProperty(globalThis, name);
  }
});

function installStorage(locale?: string): MemoryStorage {
  const storage = new MemoryStorage();
  if (locale !== undefined) storage.setItem(LOCALE_STORAGE_KEY, locale);
  stub("localStorage", storage);
  return storage;
}

describe("L5 i18n — Arabic chrome and RTL runtime", () => {
  test("every CHROME_EN key has a non-empty CHROME_AR key and vice versa", () => {
    const enKeys = Object.keys(CHROME_EN).sort();
    const arKeys = Object.keys(CHROME_AR).sort();
    expect(enKeys.length).toBeGreaterThanOrEqual(45);
    expect(enKeys).toEqual(arKeys);
    for (const key of enKeys) {
      expect(CHROME_EN[key]?.trim().length ?? 0).toBeGreaterThan(0);
      expect(CHROME_AR[key]?.trim().length ?? 0).toBeGreaterThan(0);
    }
    const nonArabicAllowed = new Set(["brand", "languageSwitch"]);
    for (const key of arKeys) {
      if (nonArabicAllowed.has(key)) continue;
      expect(/[\u0600-\u06FF]/.test(CHROME_AR[key] ?? "")).toBe(true);
    }
    expect(CHROME_EN.brand).toBe("THE PART WALL");
    expect(CHROME_AR.brand).toBe("THE PART WALL");
  });

  test("chrome exact spot strings EN and AR match the authored table", () => {
    const spots: Array<[string, string, string]> = [
      ["navHome", "Home", "الرئيسية"],
      ["navDataLab", "Data Lab", "مختبر البيانات"],
      ["copy", "Copy", "نسخ"],
      ["close", "Close", "إغلاق"],
      ["reset", "Reset", "إعادة ضبط"],
      ["statusPassed", "Passed", "ناجح"],
      ["statusFailed", "Failed", "فشل"],
      ["statusBlocked", "Blocked", "محجوب"],
      ["statusNotVerified", "NOT VERIFIED", "غير مُتحقَّق"],
      ["foldHowItWorks", "How it works", "كيف يعمل"],
      ["foldProof", "Proof", "الدليل"],
      ["switchByHand", "By hand", "يدويًا"],
      ["switchQuick", "Data Lab (quick)", "مختبر البيانات (سريع)"],
      ["progressHeading", "Progress", "التقدم"],
      ["progressVisited", "{visited} of {total} screens visited", "{visited} من {total} شاشة تمت زيارتها"],
      ["languageSwitch", "العربية", "English"],
      ["resetProgressTitle", "Reset progress", "إعادة ضبط التقدم"],
      ["resetProgressConfirm", "Reset my progress", "إعادة ضبط تقدمي"],
      ["progressResetSuccess", "Progress reset. Only visit marks were cleared.", "تمت إعادة ضبط التقدم. مسح علامات الزيارة فقط."],
      ["predictionLabel", "Prediction only; nothing is recorded as a product result.", "توقع فقط؛ لا يُسجَّل شيء كنتيجة للمنتج."],
      ["showAnswer", "Show answer", "أظهر الإجابة"],
      ["dataLabBanner", "Preparation only — Data Lab never performs the behaviour under test.", "تحضير فقط — لا ينفذ مختبر البيانات السلوك محل الاختبار."],
      ["notFoundHeading", "Not found", "غير موجود"],
      ["notFoundBody", "This address does not match a screen.", "هذا العنوان لا يطابق أي شاشة."],
      ["notFoundBack", "Back to Home", "العودة إلى الرئيسية"],
    ];
    for (const [key, en, ar] of spots) {
      expect(CHROME_EN[key]).toBe(en);
      expect(CHROME_AR[key]).toBe(ar);
    }
  });

  test("body copy catalog strings are English-only (only quoted product subject/merchant names carry Arabic)", () => {
    const bodyCatalog = {
      SCREENS,
      AREAS,
      CASE_A_ACTIONS,
      CASE_A_PREDICTION,
      CASE_A_PREP,
      CASE_B_ACTIONS,
      CASE_B_PREDICTION,
      CASE_B_PREP,
      A13_ACTIONS,
      A13_PAGE,
      A13_PREDICTION,
      DATA_LAB_ACTIONS,
      DATA_LAB_COPY,
      HOME_CONTENT,
      HOME_PROMISES,
      HOME_WALL_CARDS,
      TERMS,
      RECIPES,
      PREDICTIONS,
      STATES_CONTENT,
      HELP_CONTENT,
      NOTES_CONTENT,
      VERIFIER_SPECS,
      STEPS_METADATA,
    };
    const allowedProductNames = [
      "زينب الغرياني للمواد الغذائية - مصراتة",
      "عمر الورفي للإلكترونيات - بنغازي",
    ];
    const strings: string[] = [];
    const seen = new Set<unknown>();
    const collect = (value: unknown): void => {
      if (typeof value === "string") {
        strings.push(value);
        return;
      }
      if (!value || typeof value !== "object" || seen.has(value)) return;
      seen.add(value);
      if (Array.isArray(value)) {
        for (const item of value) collect(item);
        return;
      }
      for (const item of Object.values(value as Record<string, unknown>)) collect(item);
    };
    collect(bodyCatalog);
    expect(strings.length).toBeGreaterThan(1000);
    expect(strings.some((s) => allowedProductNames.some((name) => s.includes(name)))).toBe(true);
    const offenders: string[] = [];
    for (const s of strings) {
      let stripped = s;
      for (const name of allowedProductNames) stripped = stripped.split(name).join("");
      if (/[\u0600-\u06FF]/.test(stripped)) offenders.push(s.slice(0, 160));
    }
    expect(offenders).toEqual([]);
  });

  test("getLocale defaults to en, reads uat.locale, and ignores unknown values", () => {
    Reflect.deleteProperty(globalThis, "localStorage");
    expect(getLocale()).toBe("en");
    expect(t("navHome")).toBe("Home");
    expect(t("copy")).toBe("Copy");

    installStorage("ar");
    expect(getLocale()).toBe("ar");
    expect(t("navHome")).toBe("الرئيسية");
    expect(t("copy")).toBe("نسخ");
    expect(t("languageSwitch")).toBe("English");
    expect(t("brand")).toBe("THE PART WALL");
    expect(t("close")).toBe("إغلاق");
    expect(t("progressVisited")).toBe("{visited} من {total} شاشة تمت زيارتها");

    installStorage("fr");
    expect(getLocale()).toBe("en");
    expect(t("navHome")).toBe("Home");
  });

  test("t() returns the exact table value for the requested locale and falls back to the key", () => {
    installStorage();
    expect(t("navDataLab", "ar")).toBe("مختبر البيانات");
    expect(t("navDataLab", "en")).toBe("Data Lab");
    expect(t("statusPassed", "ar")).toBe("ناجح");
    expect(t("statusFailed", "ar")).toBe("فشل");
    expect(t("statusBlocked", "ar")).toBe("محجوب");
    expect(t("statusNotVerified", "ar")).toBe("غير مُتحقَّق");
    expect(t("foldHowItWorks", "ar")).toBe("كيف يعمل");
    expect(t("foldProof", "ar")).toBe("الدليل");
    expect(t("switchByHand", "ar")).toBe("يدويًا");
    expect(t("switchQuick", "ar")).toBe("مختبر البيانات (سريع)");
    expect(t("progressHeading", "ar")).toBe("التقدم");
    expect(t("languageSwitch", "en")).toBe("العربية");
    expect(t("languageSwitch", "ar")).toBe("English");
    expect(t("no-such-chrome-key")).toBe("no-such-chrome-key");
  });

  test("setLocale stores uat.locale and reloads", () => {
    const storage = installStorage();
    let reloads = 0;
    stub("window", { location: { reload: () => { reloads += 1; } } });
    setLocale("ar");
    expect(storage.getItem(LOCALE_STORAGE_KEY)).toBe("ar");
    expect(getLocale()).toBe("ar");
    expect(reloads).toBe(1);
    setLocale("en");
    expect(storage.getItem(LOCALE_STORAGE_KEY)).toBe("en");
    expect(getLocale()).toBe("en");
    expect(reloads).toBe(2);
  });

  test("applyDocumentLocale sets html lang/dir and keeps main dir=ltr in Arabic", () => {
    const htmlAttrs: Record<string, string> = {};
    const mainAttrs: Record<string, string> = {};
    const mains = [{ setAttribute(name: string, value: string) { mainAttrs[name] = value; } }];
    stub("document", {
      documentElement: { setAttribute(name: string, value: string) { htmlAttrs[name] = value; } },
      querySelectorAll(selector: string) {
        return selector === "main" ? mains : [];
      },
    });

    installStorage("ar");
    expect(applyDocumentLocale()).toBe("ar");
    expect(htmlAttrs.lang).toBe("ar");
    expect(htmlAttrs.dir).toBe("rtl");
    expect(mainAttrs.dir).toBe("ltr");

    installStorage("en");
    expect(applyDocumentLocale()).toBe("en");
    expect(htmlAttrs.lang).toBe("en");
    expect(htmlAttrs.dir).toBe("ltr");

    delete (globalThis as { document?: unknown }).document;
    expect(applyDocumentLocale()).toBe("en");
  });

  test("i18n runtime, shell and CSS wire the locale toggle and logical RTL properties", () => {
    const i18nSource = readFileSync(resolve(repoRoot, "uat-studio/web/src/i18n.ts"), "utf8");
    expect(i18nSource).toContain("getLocale");
    expect(i18nSource).toContain("setLocale");
    expect(i18nSource).toContain("applyDocumentLocale");
    expect(i18nSource).toContain("uat.locale");
    const shellSource = readFileSync(resolve(repoRoot, "uat-studio/web/src/views/shell.ts"), "utf8");
    expect(shellSource).toContain('t("languageSwitch")');
    expect(shellSource).toContain("uatLocaleToggle");
    expect(shellSource).toContain("setLocale");
    expect(shellSource).toContain('dir: "ltr"');
    const css = readFileSync(resolve(repoRoot, "uat-studio/web/src/styles.css"), "utf8");
    expect(css).toContain("inset-inline");
    expect(css).toContain("padding-inline");
    expect(css).toContain("margin-inline");
  });
});
