import { ApiError } from "./error";

/**
 * S-SEC-08: the application redirect allowlist is enforced where it matters.
 *
 * A merchant may store `redirectDomainAllowlist` on its application; until this
 * helper existed the value was never consulted on the payer path, so a payment
 * link could send the payer to any host (open redirect / phishing). The same
 * host comparison is used by link creation and by the checkout summary, so a
 * stored link created before the check existed also cannot redirect off-list.
 *
 * Rules:
 *  - an allowlist entry is a bare hostname (`shop.example.com`), an https
 *    origin (`https://shop.example.com`) or an http localhost origin;
 *  - the redirect must be an absolute http(s) URL without credentials;
 *  - hostnames compare exactly and case-insensitively (no wildcard entries);
 *  - an empty allowlist allows **no** redirect (fail closed).
 */

const HOSTNAME = /^(?=.{1,253}$)(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$|^localhost$/;

/** Accepts a bare hostname or an https origin and normalises it to lowercase. */
export const normalizeRedirectDomain = (raw: string): string => {
  const value = raw.trim().toLowerCase();
  if (HOSTNAME.test(value)) return value;
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    throw new ApiError(400, "REDIRECT_DOMAIN_INVALID", "A redirect domain must be a hostname or an https origin", { value: raw });
  }
  if (url.protocol !== "https:" || url.username || url.password || (url.pathname !== "/" && url.pathname !== "") || url.search || url.hash) {
    throw new ApiError(400, "REDIRECT_DOMAIN_INVALID", "A redirect domain must be a hostname or an https origin", { value: raw });
  }
  return url.origin;
};

/** The host of a stored allowlist entry, or null when it is not a usable entry. */
const allowlistHostname = (entry: unknown): string | null => {
  const value = String(entry ?? "").trim().toLowerCase();
  if (!value || value === "*" || value.startsWith("*.")) return null;
  if (HOSTNAME.test(value)) return value;
  try {
    const url = new URL(value);
    if (url.username || url.password) return null;
    return url.hostname.toLowerCase() || null;
  } catch {
    return null;
  }
};

/** The hostname of a merchant redirect URL, or null when it is not an absolute http(s) URL. */
export const redirectHostname = (raw: string | null | undefined): string | null => {
  if (typeof raw !== "string" || raw.trim() === "") return null;
  try {
    const url = new URL(raw.trim());
    if (url.protocol !== "https:" && url.protocol !== "http:") return null;
    if (url.username || url.password) return null;
    return url.hostname.toLowerCase() || null;
  } catch {
    return null;
  }
};

export const isRedirectDomainAllowed = (
  redirectUrl: string | null | undefined,
  allowlist: unknown,
): boolean => {
  const host = redirectHostname(redirectUrl);
  if (!host) return false;
  const entries = Array.isArray(allowlist) ? allowlist : [];
  return entries.some((entry) => allowlistHostname(entry) === host);
};

/**
 * The redirect URL to hand to the payer, or null when it is not on the
 * application allowlist. Used by the checkout summary: a link stored before
 * the creation-time check (or changed directly in the database) never becomes
 * a live open redirect.
 */
export const allowedRedirectUrl = (
  redirectUrl: string | null | undefined,
  allowlist: unknown,
): string | null => {
  if (typeof redirectUrl !== "string" || redirectUrl.trim() === "") return null;
  return isRedirectDomainAllowed(redirectUrl, allowlist) ? redirectUrl.trim() : null;
};
