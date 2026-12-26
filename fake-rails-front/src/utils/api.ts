const USER_KEY = "fake-rails-user";
const CSRF_KEY = "fake-rails-csrf";

import type { ReadyResponse } from "@/types/api";

export interface TesterUser {
  username: string;
  environment?: string;
  allowInProduction?: boolean;
  role?: string;
  executionPlane?: string;
  merchantScope?: string;
}

const storage = (): Storage | null => {
  try {
    return typeof localStorage !== "undefined" ? localStorage : null;
  } catch {
    return null;
  }
};

export const getCsrfToken = (): string => storage()?.getItem(CSRF_KEY) ?? "";
export const setCsrfToken = (token: string): void => {
  if (token) storage()?.setItem(CSRF_KEY, token);
  else storage()?.removeItem(CSRF_KEY);
};
export const getUser = (): TesterUser | null => {
  const raw = storage()?.getItem(USER_KEY);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as TesterUser;
  } catch {
    return null;
  }
};
export const setUser = (user: TesterUser): void => storage()?.setItem(USER_KEY, JSON.stringify(user));
export const clearSession = (): void => {
  storage()?.removeItem(USER_KEY);
  storage()?.removeItem(CSRF_KEY);
  // Drop the legacy bearer key if an older portal build wrote one.
  storage()?.removeItem("fake-rails-token");
};
export const isAuthenticated = (): boolean => Boolean(getUser() || getCsrfToken());

export class ApiRequestError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details?: unknown;
  constructor(status: number, code: string, message: string, details?: unknown) {
    super(message);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

type ErrorPayload = {
  code?: string;
  message?: string;
  details?: unknown;
  error?: { code?: string; message?: string; details?: unknown } | string;
};

const parseErrorPayload = (payload: unknown, fallbackMessage: string): { code: string; message: string; details?: unknown } => {
  const record = (payload && typeof payload === "object" ? payload : {}) as ErrorPayload;
  const nested = record.error && typeof record.error === "object" ? record.error : null;
  const code = nested?.code ?? record.code ?? "REQUEST_FAILED";
  const message = nested?.message ?? record.message ?? ((typeof record.error === "string" ? record.error : "") || fallbackMessage);
  const details = nested?.details ?? record.details;
  return { code, message: message || fallbackMessage || "Request failed", details };
};

export interface ApiOptions {
  method?: string;
  body?: unknown;
  headers?: Record<string, string>;
  query?: Record<string, string | number | boolean | null | undefined>;
  skipAuthRedirect?: boolean;
}

const buildUrl = (path: string, query?: ApiOptions["query"]): string => {
  if (!query) return path;
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value === undefined || value === null || value === "") continue;
    params.set(key, String(value));
  }
  const encoded = params.toString();
  if (!encoded) return path;
  return `${path}${path.includes("?") ? "&" : "?"}${encoded}`;
};

export const withQuery = (path: string, query: Record<string, string | number | boolean | null | undefined>): string =>
  buildUrl(path, query);

const redirectToLogin = (): void => {
  if (typeof window === "undefined") return;
  const location = window.location;
  const path = location?.pathname ?? "";
  if (path.startsWith("/hosted") || path === "/login") return;
  const target = `${path}${location?.search ?? ""}${location?.hash ?? ""}`;
  window.location.assign(`/login?redirect=${encodeURIComponent(target)}`);
};

export const newIdempotencyKey = (): string => {
  const cryptoApi = (globalThis as { crypto?: { randomUUID?: () => string } }).crypto;
  if (cryptoApi?.randomUUID) return cryptoApi.randomUUID();
  const random = Math.random().toString(36).slice(2);
  return `portal-${Date.now().toString(36)}-${random}`;
};

const MUTATION_METHODS = new Set(["POST", "PUT", "PATCH", "DELETE"]);

export const buildPortalHeaders = (
  method: string,
  extra?: Record<string, string>,
  includeIdempotency = true,
  csrfToken = "",
): Record<string, string> => {
  // The portal session is an HttpOnly cookie (appended automatically by the browser); the
  // bearer token is never stored or sent by the browser. Mutations prove CSRF with the
  // double-submit header from the login / auth-me response.
  const headers: Record<string, string> = {
    "content-type": "application/json",
    ...(extra ?? {}),
  };
  if (MUTATION_METHODS.has(method.toUpperCase())) {
    if (csrfToken && !Object.keys(headers).some((name) => name.toLowerCase() === "x-csrf-token")) {
      headers["X-CSRF-Token"] = csrfToken;
    }
    if (includeIdempotency) {
      const hasKey = Object.keys(headers).some((name) => name.toLowerCase() === "idempotency-key");
      if (!hasKey) headers["Idempotency-Key"] = newIdempotencyKey();
    }
  }
  return headers;
};

export const api = async <T = unknown>(path: string, options: ApiOptions = {}): Promise<T> => {
  const method = options.method ?? "GET";
  let response: Response;
  try {
    response = await fetch(buildUrl(path, options.query), {
      method,
      headers: buildPortalHeaders(method, options.headers, true, getCsrfToken()),
      credentials: "same-origin",
      ...(options.body !== undefined ? { body: JSON.stringify(options.body) } : {}),
    });
  } catch (error) {
    throw new ApiRequestError(
      0,
      "NETWORK_ERROR",
      error instanceof Error ? error.message : "Network request failed",
    );
  }
  if (response.status === 401) {
    clearSession();
    if (!options.skipAuthRedirect) redirectToLogin();
  }
  if (!response.ok) {
    const payload = await response.json().catch(() => ({}));
    const parsed = parseErrorPayload(payload, response.statusText);
    throw new ApiRequestError(response.status, parsed.code, parsed.message, parsed.details);
  }
  const contentType = response.headers.get("content-type") ?? "";
  if (contentType.includes("application/json")) {
    return (await response.json()) as T;
  }
  return (await response.text()) as unknown as T;
};

/**
 * Revokes the current server-side session (jti) before clearing local state. Best effort:
 * local credentials are always cleared even if the network call fails or the session is gone.
 */
export const logoutSession = async (): Promise<void> => {
  try {
    if (getUser() || getCsrfToken()) {
      await api<{ ok?: boolean }>("/portal-api/auth/logout", {
        method: "POST",
        body: {},
        skipAuthRedirect: true,
      });
    }
  } catch {
    /* logout is best effort; local state is always cleared below */
  } finally {
    clearSession();
  }
};

/** Unauthenticated GET for health and other public diagnostic endpoints. */
export const publicJson = async <T = unknown>(path: string): Promise<T> => {
  let response: Response;
  try {
    response = await fetch(path, { headers: { accept: "application/json" } });
  } catch (error) {
    throw new ApiRequestError(0, "NETWORK_ERROR", error instanceof Error ? error.message : "Network request failed");
  }
  if (!response.ok) {
    const payload = await response.json().catch(() => ({}));
    const parsed = parseErrorPayload(payload, response.statusText);
    throw new ApiRequestError(response.status, parsed.code, parsed.message, parsed.details);
  }
  return (await response.json()) as T;
};

export interface ReadinessProbe {
  ok: boolean;
  status: number;
  ms: number;
  data: ReadyResponse | null;
  error?: ApiRequestError;
}

/**
 * Probes `/ready` and keeps the 503 body so the portal can surface store, schema,
 * worker loops and queue state for a degraded service instead of a generic error.
 */
export const probeReadiness = async (): Promise<ReadinessProbe> => {
  const started = typeof performance !== "undefined" ? performance.now() : Date.now();
  const elapsed = (): number => Math.round((typeof performance !== "undefined" ? performance.now() : Date.now()) - started);
  let response: Response;
  try {
    response = await fetch("/ready", { headers: { accept: "application/json" }, cache: "no-store" });
  } catch (error) {
    return {
      ok: false,
      status: 0,
      ms: elapsed(),
      data: null,
      error: new ApiRequestError(0, "NETWORK_ERROR", error instanceof Error ? error.message : "Network request failed"),
    };
  }
  const payload = (await response.json().catch(() => null)) as ReadyResponse | null;
  const ready = Boolean(payload && payload.ready === true);
  const ok = response.ok && ready;
  if (!payload) {
    return {
      ok: false,
      status: response.status,
      ms: elapsed(),
      data: null,
      error: new ApiRequestError(response.status || 503, "READINESS_UNAVAILABLE", response.statusText || "Readiness endpoint unavailable"),
    };
  }
  return {
    ok,
    status: response.status,
    ms: elapsed(),
    data: payload,
    ...(ok
      ? {}
      : {
          error: new ApiRequestError(
            response.status || 503,
            "NOT_READY",
            typeof payload.status === "string" && payload.status ? payload.status : "Service not ready",
            payload,
          ),
        }),
  };
};

/** Authenticated binary POST used by statement downloads. */
export const requestBlob = async (
  path: string,
  body: unknown,
  options: { method?: string; headers?: Record<string, string> } = {},
): Promise<{ blob: Blob; contentType: string; filename: string | null }> => {
  const method = options.method ?? "POST";
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      headers: buildPortalHeaders(method, options.headers, true, getCsrfToken()),
      credentials: "same-origin",
      ...(body !== undefined ? { body: JSON.stringify(body) } : {}),
    });
  } catch (error) {
    throw new ApiRequestError(0, "NETWORK_ERROR", error instanceof Error ? error.message : "Network request failed");
  }
  if (response.status === 401) {
    clearSession();
    redirectToLogin();
  }
  if (!response.ok) {
    const payload = await response.json().catch(() => ({}));
    const parsed = parseErrorPayload(payload, response.statusText);
    throw new ApiRequestError(response.status, parsed.code, parsed.message, parsed.details);
  }
  const disposition = response.headers.get("content-disposition") ?? "";
  const filenameMatch = /filename="?([^";]+)"?/i.exec(disposition);
  return {
    blob: await response.blob(),
    contentType: response.headers.get("content-type") ?? "",
    filename: filenameMatch?.[1] ?? null,
  };
};

export const triggerBlobDownload = (blob: Blob, filename: string): void => {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  anchor.style.display = "none";
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
};

export interface StatementGenerateRequest {
  gatewayCode: string;
  from?: string;
  to?: string;
  format?: string;
  merchantId?: string;
  currency?: string;
  anomalies?: {
    feeVariancePercent?: number;
    feeVarianceAmount?: number | string;
    omitOne?: boolean;
    addUnrecorded?: boolean;
  };
}

export interface StatementGenerateResult {
  kind: "json" | "file";
  json?: {
    id: string;
    gatewayCode: string;
    currency?: string;
    from: string;
    to: string;
    rows?: number;
    lines: Array<Record<string, unknown>>;
  };
  blob?: Blob;
  filename?: string;
}

export const generateStatement = async (body: StatementGenerateRequest): Promise<StatementGenerateResult> => {
  const format = body.format ?? "csv";
  if (format === "json") {
    const json = await api<{
      id: string;
      gatewayCode: string;
      currency?: string;
      from: string;
      to: string;
      rows?: number;
      lines: Array<Record<string, unknown>>;
    }>("/portal-api/statements/generate", { method: "POST", body });
    return { kind: "json", json, filename: `${body.gatewayCode}-statement.json` };
  }
  const { blob, filename } = await requestBlob("/portal-api/statements/generate", body);
  return {
    kind: "file",
    blob,
    filename: filename ?? `${body.gatewayCode}-statement.${format}`,
  };
};

/** Downloads a stored statement by regenerating it server-side without creating a new row. */
export const downloadStoredStatement = async (
  id: string,
  format = "csv",
): Promise<{ blob: Blob; filename: string }> => {
  const { blob, filename } = await requestBlob(
    `/portal-api/statements/${encodeURIComponent(id)}/download`,
    {},
  );
  return { blob, filename: filename ?? `statement-${id}.${format}` };
};

export const download = async (path: string, body: unknown, filename: string): Promise<void> => {
  const { blob, filename: serverFilename } = await requestBlob(path, body);
  triggerBlobDownload(blob, serverFilename ?? filename);
};

/** The stream URL carries a 30s single-use ticket, never the session token (GAP-024). */
export const streamUrl = async (): Promise<string> => {
  const { ticket } = await api<{ ticket: string }>("/portal-api/transactions/stream-ticket", { method: "POST", body: {} });
  return `/portal-api/transactions/stream?ticket=${encodeURIComponent(ticket)}`;
};

export const HOSTED_ACTION_HEADER = "x-hosted-action-token";

const currentPlaneQuery = (): Record<string, string | undefined> => {
  if (typeof window === "undefined") return {};
  const params = new URLSearchParams(window.location.search);
  const plane = params.get("plane") ?? params.get("executionPlane") ?? params.get("execution_plane");
  return { plane: plane && plane.trim() ? plane.trim() : undefined };
};

/** Loads a hosted session and posts one tester action with the session-bound action token. */
export const postHostedAction = async <T = unknown>(reference: string, action: string): Promise<T> => {
  const plane = currentPlaneQuery();
  const session = await api<{ action_token?: string }>(
    buildUrl(`/portal-api/hosted/session/${encodeURIComponent(reference)}`, plane),
  );
  return api<T>(
    buildUrl(`/portal-api/hosted/session/${encodeURIComponent(reference)}/action`, plane),
    {
      method: "POST",
      body: { action },
      headers: session.action_token ? { [HOSTED_ACTION_HEADER]: session.action_token } : {},
    },
  );
};
