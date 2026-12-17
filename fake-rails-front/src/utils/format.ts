export const safeJsonParse = <T = unknown>(value: unknown, fallback: T): T => {
  if (typeof value !== "string" || !value.trim()) return fallback;
  try {
    return JSON.parse(value) as T;
  } catch {
    return fallback;
  }
};

export const prettyJson = (value: unknown): string => {
  if (typeof value === "string") {
    try {
      return JSON.stringify(JSON.parse(value), null, 2);
    } catch {
      return value;
    }
  }
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value ?? "");
  }
};

export const formatDateTime = (value: string | null | undefined, locale: string): string => {
  if (!value) return "—";
  const parsed = new Date(value);
  if (Number.isNaN(parsed.getTime())) return value;
  try {
    return parsed.toLocaleString(locale === "ar" ? "ar-LY" : "en-GB", {
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
  } catch {
    return parsed.toISOString().replace("T", " ").replace(/\.\d+Z$/, " UTC");
  }
};

export const formatDate = (value: string | null | undefined): string => {
  if (!value) return "";
  const parsed = new Date(value);
  if (Number.isNaN(parsed.getTime())) return value;
  return parsed.toISOString().slice(0, 10);
};

export const todayIso = (): string => new Date().toISOString().slice(0, 10);

export const daysAgoIso = (days: number): string => {
  const date = new Date(Date.now() - days * 86_400_000);
  return date.toISOString().slice(0, 10);
};

export const startOfDayIso = (date: string): string | undefined => (date ? `${date}T00:00:00.000Z` : undefined);
export const endOfDayIso = (date: string): string | undefined => (date ? `${date}T23:59:59.999Z` : undefined);

export const shortId = (value: string | null | undefined, length = 10): string => {
  if (!value) return "—";
  return value.length > length ? `${value.slice(0, length)}…` : value;
};

export const isOpenStatus = (status: string | null | undefined): boolean => {
  const normalized = String(status ?? "").trim().toUpperCase();
  return normalized === "INITIATED" || normalized === "AWAITING_ACTION" || normalized === "AUTHORIZED";
};

export const isCapturedStatus = (status: string | null | undefined): boolean => {
  const normalized = String(status ?? "").trim().toUpperCase();
  return ["PAID", "SUCCEEDED", "CAPTURED", "PARTIALLY_REFUNDED", "REFUNDED"].includes(normalized);
};

export const parseAnomalies = (raw: string | null | undefined): Record<string, unknown> => safeJsonParse<Record<string, unknown>>(raw, {});

export const asNumber = (value: unknown, fallback = 0): number => {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : fallback;
};

export const ensureArray = <T = unknown>(value: unknown): T[] => (Array.isArray(value) ? (value as T[]) : []);
