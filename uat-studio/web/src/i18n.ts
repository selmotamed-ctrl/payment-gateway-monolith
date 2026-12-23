import { CHROME_AR, CHROME_EN } from "../../catalog/l5/index.ts";

export type Locale = "en" | "ar";

export const LOCALE_STORAGE_KEY = "uat.locale";

interface LocaleStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

interface LocaleElement {
  setAttribute(name: string, value: string): void;
}

interface LocaleDocument {
  documentElement?: LocaleElement | null;
  querySelectorAll(selector: string): ArrayLike<LocaleElement>;
}

interface LocaleWindow {
  location?: { reload?: () => void };
}

function readStorage(): LocaleStorage | null {
  try {
    return (globalThis as { localStorage?: LocaleStorage }).localStorage ?? null;
  } catch {
    return null;
  }
}

export function getLocale(): Locale {
  try {
    const raw = readStorage()?.getItem(LOCALE_STORAGE_KEY);
    return raw === "ar" ? "ar" : "en";
  } catch {
    return "en";
  }
}

export function setLocale(locale: Locale): void {
  try {
    readStorage()?.setItem(LOCALE_STORAGE_KEY, locale);
  } catch {
    // Storage unavailable (private mode): reload still falls back to English.
  }
  const win = (globalThis as { window?: LocaleWindow }).window;
  const location = win?.location ?? (globalThis as { location?: { reload?: () => void } }).location;
  if (location && typeof location.reload === "function") {
    location.reload();
  }
}

export function t(key: string, locale: Locale = getLocale()): string {
  const table = locale === "ar" ? CHROME_AR : CHROME_EN;
  return table[key] ?? key;
}

export function applyDocumentLocale(): Locale {
  const locale = getLocale();
  const doc = (globalThis as { document?: LocaleDocument }).document;
  if (!doc) return locale;
  const html = doc.documentElement;
  if (html) {
    html.setAttribute("lang", locale);
    html.setAttribute("dir", locale === "ar" ? "rtl" : "ltr");
  }
  if (locale === "ar") {
    const mains = doc.querySelectorAll("main");
    for (let index = 0; index < mains.length; index += 1) {
      const main = mains[index];
      if (main) main.setAttribute("dir", "ltr");
    }
  }
  return locale;
}
