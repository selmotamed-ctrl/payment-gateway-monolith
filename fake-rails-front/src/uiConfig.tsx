import type { PgUiConfig } from "@pg/ui";
import { copyToClipboard } from "@pg/ui";
import { i18n } from "@/plugins/i18n";
import { askConfirm } from "@/utils/confirm";
import { ApiRequestError } from "@/utils/api";

/** Host services the shared design system needs from the Fake Rails tester. */
export const createUiConfig = (router: any): PgUiConfig => ({
  i18n: { t: i18n.global.t as any, locale: i18n.global.locale as any },
  getLocale: () => (String(i18n.global.locale.value) === "ar" ? "ar" : "en"),
  resolveHref: (to) => {
    try {
      return router?.resolve?.(to)?.href ?? (typeof to === "string" ? to : "");
    } catch {
      return typeof to === "string" ? to : "";
    }
  },
  navigate: (to) => router?.push?.(to),
  copyText: async (text) => {
    try {
      await copyToClipboard(text);
      return true;
    } catch {
      return false;
    }
  },
  extractApiError: (error) => {
    if (error instanceof ApiRequestError) return { message: error.message, error: error.code };
    if (error instanceof Error) return { message: error.message };
    return null;
  },
  confirm: (options) =>
    askConfirm({
      title: options.title,
      message: options.message,
      confirmLabel: options.submitButtonLabel,
      tone: options.type === "danger" ? "danger" : "primary",
    }),
});
