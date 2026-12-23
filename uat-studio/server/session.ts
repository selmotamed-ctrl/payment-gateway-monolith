import { timingSafeEqual } from "node:crypto";
import type { StoredSession, UatStore } from "./store.ts";

export const SESSION_COOKIE = "uat_sid";
export const CSRF_HEADER = "x-pg-uat-csrf";
export const UAT_ALLOW_NON_LOOPBACK_ENV = "UAT_ALLOW_NON_LOOPBACK";

const DEFAULT_ALLOWED_HOSTS = ["127.0.0.1", "localhost", "[::1]"];
const LOOPBACK_HOSTS = new Set(["127.0.0.1", "::1", "localhost"]);

function normalizeHost(raw: string): string {
  const host = raw.trim().toLowerCase();
  if (!host) return "";
  if (host.startsWith("[")) {
    const end = host.indexOf("]");
    if (end !== -1) return host.slice(1, end);
  }
  const firstColon = host.indexOf(":");
  if (firstColon !== -1 && host.indexOf(":", firstColon + 1) === -1) {
    return host.slice(0, firstColon);
  }
  return host;
}

export function allowedHosts(): string[] {
  const raw = process.env.UAT_ALLOWED_HOSTS;
  const source = raw && raw.trim() ? raw.split(",") : DEFAULT_ALLOWED_HOSTS;
  return source.map((entry) => normalizeHost(entry)).filter((entry) => entry.length > 0);
}

export function bindGuard(host: string): { ok: true } | { ok: false; message: string } {
  const normalized = normalizeHost(host);
  if (LOOPBACK_HOSTS.has(normalized)) return { ok: true };
  const allow = process.env[UAT_ALLOW_NON_LOOPBACK_ENV] === "true";
  const allowedRaw = (process.env.UAT_ALLOWED_HOSTS ?? "").trim();
  if (allow && allowedRaw.length > 0 && allowedHosts().includes(normalized)) {
    return { ok: true };
  }
  return {
    ok: false,
    message:
      "UAT refuses to bind a non-loopback host without UAT_ALLOW_NON_LOOPBACK=true and UAT_ALLOWED_HOSTS",
  };
}

export function requestHostAllowed(req: Request): boolean {
  const hostHeader = req.headers.get("host") ?? "";
  if (!hostHeader.trim()) return false;
  const host = normalizeHost(hostHeader);
  return allowedHosts().includes(host);
}

export function checkOrigin(req: Request): boolean {
  const site = req.headers.get("sec-fetch-site");
  if (site !== null) {
    const value = site.trim().toLowerCase();
    return value === "same-origin" || value === "none";
  }
  const origin = req.headers.get("origin");
  if (origin === null) return true;
  if (!origin.trim() || origin.trim().toLowerCase() === "null") return false;
  let parsed: URL;
  try {
    parsed = new URL(origin);
  } catch {
    return false;
  }
  const host = req.headers.get("host") ?? "";
  if (!host.trim()) return false;
  return parsed.host.toLowerCase() === host.trim().toLowerCase();
}

function readSessionId(req: Request): string | null {
  const header = req.headers.get("cookie");
  if (!header) return null;
  for (const part of header.split(";")) {
    const index = part.indexOf("=");
    if (index === -1) continue;
    const name = part.slice(0, index).trim();
    if (name !== SESSION_COOKIE) continue;
    const value = part.slice(index + 1).trim();
    if (value) return value;
  }
  return null;
}

export function getOrCreateSession(
  req: Request,
  store: UatStore,
): { session: StoredSession; created: boolean } {
  const existingId = readSessionId(req);
  if (existingId) {
    const existing = store.getSession(existingId);
    if (existing) return { session: existing, created: false };
  }
  const created = store.createSession();
  const session = store.getSession(created.id);
  if (!session) throw new Error("Failed to load newly created UAT session.");
  return { session, created: true };
}

export function requireSession(req: Request, store: UatStore): StoredSession | null {
  const id = readSessionId(req);
  if (!id) return null;
  return store.getSession(id);
}

export function requireCsrf(req: Request, session: StoredSession): boolean {
  const provided = req.headers.get(CSRF_HEADER);
  if (!provided || !session.csrfToken) return false;
  const providedBytes = Buffer.from(provided, "utf8");
  const expectedBytes = Buffer.from(session.csrfToken, "utf8");
  if (providedBytes.length !== expectedBytes.length) return false;
  return timingSafeEqual(providedBytes, expectedBytes);
}

export function cookieHeader(sessionId: string, secure = false): string {
  const parts = [
    `${SESSION_COOKIE}=${sessionId}`,
    "HttpOnly",
    "SameSite=Strict",
    "Path=/",
    "Max-Age=2592000",
  ];
  if (secure) parts.push("Secure");
  return parts.join("; ");
}
