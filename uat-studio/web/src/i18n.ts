import { CHROME_AR, CHROME_EN } from "../../catalog/l5/index.ts";

export type Locale = "en" | "ar";

export function readLocale(): Locale {
  return "en";
}

export function t(key: string, locale: Locale = "en"): string {
  return (locale === "ar" ? CHROME_AR : CHROME_EN)[key] ?? key;
}
