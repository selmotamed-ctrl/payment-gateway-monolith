import { createI18n } from "vue-i18n";
import { appCatalogue } from "@/constants/i18nCatalogue";

const buildAppMessages = () => {
  const en: Record<string, string> = {};
  const ar: Record<string, string> = {};
  for (const [key, pair] of Object.entries(appCatalogue)) {
    en[key] = pair[0];
    ar[key] = pair[1];
  }
  return { en, ar };
};

const appMessages = buildAppMessages();

export const messages = {
  en: { ...appMessages.en },
  ar: { ...appMessages.ar },
};

export const getLocaleName = (): "ar" | "en" => {
  if (typeof window === "undefined") return "en";
  try {
    return window.localStorage.getItem("locale-name") === "ar" ? "ar" : "en";
  } catch {
    return "en";
  }
};

const initialLocale = getLocaleName();

if (typeof document !== "undefined") {
  document.documentElement.setAttribute("lang", initialLocale);
  document.documentElement.setAttribute("dir", initialLocale === "ar" ? "rtl" : "ltr");
}

export const i18n = createI18n({
  legacy: false,
  globalInjection: true,
  locale: initialLocale,
  fallbackLocale: "en",
  fallbackWarn: false,
  missingWarn: false,
  messages,
});

export const setI18nLocale = (locale: "ar" | "en") => {
  i18n.global.locale.value = locale;
  try {
    window.localStorage.setItem("locale-name", locale);
  } catch {
    /* storage unavailable */
  }
  if (typeof document !== "undefined") {
    document.documentElement.setAttribute("lang", locale);
    document.documentElement.setAttribute("dir", locale === "ar" ? "rtl" : "ltr");
  }
};
