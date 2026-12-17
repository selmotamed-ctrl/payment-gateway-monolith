const TOKEN_KEY = "fake-rails-token";
const USER_KEY = "fake-rails-user";

export interface TesterUser {
  username: string;
  environment?: string;
  allowInProduction?: boolean;
  role?: string;
}

export const getToken = (): string => localStorage.getItem(TOKEN_KEY) ?? "";
export const setToken = (token: string): void => localStorage.setItem(TOKEN_KEY, token);
export const getUser = (): TesterUser | null => {
  const raw = localStorage.getItem(USER_KEY);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as TesterUser;
  } catch {
    return null;
  }
};
export const setUser = (user: TesterUser): void => localStorage.setItem(USER_KEY, JSON.stringify(user));
export const clearSession = (): void => {
  localStorage.removeItem(TOKEN_KEY);
  localStorage.removeItem(USER_KEY);
};
export const isAuthenticated = (): boolean => Boolean(getToken());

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
  const path = window.location?.pathname ?? "";
  if (path.startsWith("/hosted") || path === "/login") return;
  window.location.assign("/login");
};

export const api = async <T = unknown>(path: string, options: ApiOptions = {}): Promise<T> => {
  const token = getToken();
  let response: Response;
  try {
    response = await fetch(buildUrl(path, options.query), {
      method: options.method ?? "GET",
      headers: {
        "content-type": "application/json",
        ...(token ? { authorization: `Bearer ${token}` } : {}),
        ...(options.headers ?? {}),
      },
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

/** Authenticated binary POST used by statement downloads. */
export const requestBlob = async (
  path: string,
  body: unknown,
  options: { method?: string } = {},
): Promise<{ blob: Blob; contentType: string; filename: string | null }> => {
  const token = getToken();
  let response: Response;
  try {
    response = await fetch(path, {
      method: options.method ?? "POST",
      headers: {
        "content-type": "application/json",
        ...(token ? { authorization: `Bearer ${token}` } : {}),
      },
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
    feeVarianceAmount?: number;
    omitOne?: boolean;
    addUnrecorded?: boolean;
  };
}

export interface StatementGenerateResult {
  kind: "json" | "file";
  json?: {
    id: string;
    gatewayCode: string;
    from: string;
    to: string;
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
      from: string;
      to: string;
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

/** Loads a hosted session and posts one tester action with the session-bound action token. */
export const postHostedAction = async <T = unknown>(reference: string, action: string): Promise<T> => {
  const session = await api<{ action_token?: string }>(`/portal-api/hosted/session/${encodeURIComponent(reference)}`);
  return api<T>(`/portal-api/hosted/session/${encodeURIComponent(reference)}/action`, {
    method: "POST",
    body: { action },
    headers: session.action_token ? { [HOSTED_ACTION_HEADER]: session.action_token } : {},
  });
};
