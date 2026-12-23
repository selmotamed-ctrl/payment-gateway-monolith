/**
 * Redaction for live smoke reports and console output.
 *
 * A smoke report records HTTP exchanges, database snapshots and process logs. None of those may
 * carry a credential, a session or API token, a payer phone number or an e-mail address. This
 * module is deliberately independent of the harness so a test can feed it a hostile object.
 *
 * Rules:
 * - keys named like a secret (`authorization`, `cookie`, `password`, `token`, `otp`, ...) become
 *   `<redacted>`; `email` / `phone` keys use the same masks the core uses for notices;
 * - every other string has obvious token shapes replaced (Bearer, `pg_live_`/`pg_test_`, JWTs);
 * - object and array traversal never mutates the input.
 */

const SECRET_KEYS = new Set([
  "authorization",
  "cookie",
  "set-cookie",
  "password",
  "passwordhash",
  "secret",
  "clientsecret",
  "apikey",
  "api-key",
  "token",
  "accesstoken",
  "refreshtoken",
  "testtoken",
  "seeder_token",
  "seeder-token",
  "control_token",
  "control-token",
  "jwt",
  "jwtsecret",
  "privatekey",
  "private-key",
  "expectedotp",
  "expected_otp",
  "otp",
  "testtokenwarning",
]);

const EMAIL_KEYS = new Set(["email", "actoremail", "actor_email", "contactemail", "contact_email"]);
const PHONE_KEYS = new Set([
  "phone",
  "mobile",
  "customerphone",
  "customer_phone",
  "contactphone",
  "contact_phone",
  "payerphone",
  "payer_phone",
]);

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
const BEARER_RE = /\bBearer\s+[A-Za-z0-9._~+/=-]{8,}/g;
const API_TOKEN_RE = /\bpg_(?:live|test)_[A-Za-z0-9_-]{8,}/g;
const FAKE_RAILS_TOKEN_RE = /\bfrt_[A-Za-z0-9_-]{8,}/g;
const JWT_RE = /\beyJ[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}\b/g;
const PG_URL_RE = /\bpostgres(?:ql)?:\/\/[^\s"']+/gi;
const FREE_EMAIL_RE = /\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b/g;
const FREE_PHONE_RE = /(?:\+?218|0)9[0-9]{8}\b/g;

/** Same masking the core uses for outgoing notices (`maskEmailAddress`). */
export const maskEmail = (value: string): string => {
  const [local = "", domain = ""] = value.split("@");
  if (!domain) return value.length > 0 ? `${value.slice(0, 2)}***` : "";
  return `${local.slice(0, 2)}***@${domain}`;
};

/** Same masking the core uses for outgoing notices (`maskPhoneNumber`). */
export const maskPhone = (value: string): string => {
  const clean = value.replace(/[^\d+]/g, "");
  return clean.length >= 4 ? `*******${clean.slice(-4)}` : "*******";
};

/** Mask the password of a PostgreSQL/HTTP URL. Host, port and database stay readable. */
export const redactUrl = (url: string): string => {
  try {
    const parsed = new URL(url);
    if (parsed.password) parsed.password = "***";
    if (parsed.username && parsed.password) parsed.username = `${parsed.username}`;
    return parsed.toString();
  } catch {
    return "<invalid url>";
  }
};

const redactUrlInText = (match: string): string => redactUrl(match.replace(/[),.;]+$/, ""));

/** Replace obvious credentials inside an arbitrary log line. */
export const redactText = (value: string): string =>
  value
    .replace(PG_URL_RE, redactUrlInText)
    .replace(BEARER_RE, "Bearer <redacted>")
    .replace(JWT_RE, "<jwt>")
    .replace(API_TOKEN_RE, "<api-token>")
    .replace(FAKE_RAILS_TOKEN_RE, "<token>")
    .replace(FREE_EMAIL_RE, (match) => maskEmail(match))
    .replace(FREE_PHONE_RE, (match) => maskPhone(match));

const keyKind = (key: string): "secret" | "email" | "phone" | "other" => {
  const lower = key.toLowerCase().replace(/[\s-]/g, "_");
  if (SECRET_KEYS.has(lower) || SECRET_KEYS.has(key.toLowerCase())) return "secret";
  if (EMAIL_KEYS.has(lower)) return "email";
  if (PHONE_KEYS.has(lower)) return "phone";
  return "other";
};

const redactString = (value: string, key?: string): string => {
  if (key) {
    const kind = keyKind(key);
    if (kind === "secret") return "<redacted>";
    if (kind === "email" && EMAIL_RE.test(value)) return maskEmail(value);
    if (kind === "phone" && /\d{4,}/.test(value)) return maskPhone(value);
  }
  return redactText(value);
};

/**
 * Deep, non-mutating redaction. Arrays keep their order; objects keep their keys (a diff should
 * still show that a field was present).
 */
export const redactValue = (value: unknown, key?: string): unknown => {
  if (typeof value === "string") return redactString(value, key);
  if (typeof value === "number" || typeof value === "boolean" || value === null) {
    if (key && keyKind(key) === "secret") return "<redacted>";
    return value;
  }
  if (value === undefined) return undefined;
  if (Array.isArray(value)) return value.map((entry) => redactValue(entry));
  if (value instanceof Date) return value.toISOString();
  if (typeof value === "object") {
    const output: Record<string, unknown> = {};
    for (const [entryKey, entry] of Object.entries(value as Record<string, unknown>)) {
      output[entryKey] = redactValue(entry, entryKey);
    }
    return output;
  }
  return value;
};

/** Redact a report object before it is serialised. */
export const redactReport = <T>(value: T): T => redactValue(value) as T;

/** Pretty JSON that is already redacted; safe to print or write. */
export const redactedJson = (value: unknown): string =>
  `${JSON.stringify(redactReport(value), null, 2)}\n`;

/** A bounded, redacted tail of process output for error messages. */
export const redactedTail = (text: string, lines = 30): string => {
  const all = text.split(/\r?\n/);
  return redactText(all.slice(Math.max(0, all.length - lines)).join("\n")).trim();
};
