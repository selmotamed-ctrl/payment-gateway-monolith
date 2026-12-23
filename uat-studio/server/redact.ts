export const REDACTED = "[REDACTED]";

const HEADER_VALUE_RE = /\b(authorization|cookie|x-api-key|x-pg-csrf):\s*(?:Bearer\s+)?\S+/gi;
const BEARER_RE = /\bBearer\s+\S+/gi;
const SK_TOKEN_RE = /\bsk_(live|test)_[A-Za-z0-9]+/g;
const PG_TOKEN_RE = /\bpg_(live|test|sbx)_[A-Za-z0-9_-]+/g;
const JWT_RE = /eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+/g;
const ASSIGNMENT_RE =
  /\b(password|token|passwd|testToken|secret|csrfToken|authorization|x-api-key|x-pg-csrf|databaseUrl|DATABASE_URL|cookie|key)=[^&\s"']+/gi;
const URL_KEY_RE = /([?&]key=)(?:[A-Fa-f0-9]{16,}|[A-Za-z0-9_\-]{16,}=*)/gi;

const SECRET_OBJECT_KEYS = new Set([
  "password",
  "passwd",
  "token",
  "testtoken",
  "secret",
  "csrftoken",
  "authorization",
  "x-api-key",
  "x-pg-csrf",
  "databaseurl",
  "cookie",
  "apikey",
  "api_key",
  "webhooksecret",
  "webhook_secret",
]);

export function redactString(input: string): string {
  let out = input;
  out = out.replace(HEADER_VALUE_RE, (_match, name: string) => `${name}: ${REDACTED}`);
  out = out.replace(BEARER_RE, `Bearer ${REDACTED}`);
  out = out.replace(SK_TOKEN_RE, REDACTED);
  out = out.replace(PG_TOKEN_RE, REDACTED);
  out = out.replace(JWT_RE, REDACTED);
  out = out.replace(ASSIGNMENT_RE, (_match, name: string) => `${name}=${REDACTED}`);
  out = out.replace(URL_KEY_RE, (_match, prefix: string) => `${prefix}${REDACTED}`);
  return out;
}

export function redactValue(input: unknown, seen: WeakSet<object> = new WeakSet()): unknown {
  if (typeof input === "string") return redactString(input);
  if (input === null || typeof input !== "object") return input;
  if (seen.has(input)) return "[Circular]";
  seen.add(input);
  if (Array.isArray(input)) {
    const result = input.map((item) => redactValue(item, seen));
    seen.delete(input);
    return result;
  }
  const result: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(input as Record<string, unknown>)) {
    result[key] = SECRET_OBJECT_KEYS.has(key.toLowerCase()) ? REDACTED : redactValue(value, seen);
  }
  seen.delete(input);
  return result;
}
