import { redactString } from "./redact.ts";
import {
  apiBase,
  identityEmail,
  identityEntry,
  isIdentity,
  portalBase,
  readSecret,
  type ApiPlane,
  type Identity,
  type PortalKind,
} from "./credentials.ts";

export interface ProductResponse {
  ok: boolean;
  status: number;
  body: any;
  code?: string;
  message?: string;
}

export interface ProductRequestOptions {
  body?: unknown;
  headers?: Record<string, string>;
}

export interface SessionTokenCacheEntry {
  token: string;
  obtainedAt: number;
}

/** In-process session token cache shared by server-side verifier/Data Lab clients. */
export type SessionTokenCache = Map<string, SessionTokenCacheEntry>;

/** Shared cache for one UAT Studio process (tokens live until 401 or TTL). */
export const SERVER_SESSION_TOKEN_CACHE: SessionTokenCache = new Map();

// Product sessions live 12h; refresh slightly early so a cached token is never near expiry.
const TOKEN_CACHE_TTL_MS = 11 * 60 * 60 * 1000;

export interface ProductClientOptions {
  identity: Identity;
  readOnly?: boolean;
  /** Optional shared token cache; omitted by default so callers/tests get isolated sessions. */
  tokenCache?: SessionTokenCache;
}

export interface VerifierClients {
  verifier: ProductClient;
  datalab: ProductClient;
  operator: ProductClient;
  caseBOwner: ProductClient;
}

interface ClientState {
  identity: Identity;
  readOnly: boolean;
  token: string | null;
  tokenObtainedAt: number | null;
  tokenCache: SessionTokenCache | null;
  cacheKey: string | null;
}

const ALLOWED_METHODS = new Set(["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"]);
const REQUEST_TIMEOUT_MS = 20_000;

function failure(code: string, message: string, status = 0): ProductResponse {
  return { ok: false, status, body: null, code, message: redactString(message) };
}

function helperPath(prefix: string, pathValue: unknown): string {
  if (typeof pathValue !== "string" || !pathValue.startsWith("/")) return "";
  return `${prefix}${pathValue}`;
}

function pathProblem(fullPath: unknown): string | null {
  if (typeof fullPath !== "string" || fullPath.length === 0) {
    return "Path must be a non-empty string.";
  }
  if (!fullPath.startsWith("/api/v1/")) return "Path must start with /api/v1/.";
  if (fullPath.includes("://")) return "Path must not contain a URL scheme.";
  if (fullPath.includes("..")) return "Path must not contain traversal segments.";
  if (/\/internal\//i.test(fullPath)) return "Internal core paths are not allowed.";
  if (/[\u0000-\u001f\u007f]/.test(fullPath)) return "Path must not contain control characters.";
  let decoded: string;
  try {
    decoded = decodeURIComponent(fullPath);
  } catch {
    return "Path encoding is invalid.";
  }
  if (decoded.includes("://")) return "Path must not contain a URL scheme.";
  if (decoded.includes("..")) return "Path must not contain traversal segments.";
  if (/\/internal\//i.test(decoded)) return "Internal core paths are not allowed.";
  if (/[\u0000-\u001f\u007f]/.test(decoded)) return "Path must not contain control characters.";
  return null;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseBodyText(text: string, contentType: string): unknown {
  if (text.length === 0) return null;
  if (contentType.toLowerCase().includes("json") || /^[\s]*[\[{]/.test(text)) {
    try {
      return JSON.parse(text);
    } catch {
      return text;
    }
  }
  return text;
}

function responseCodeFromBody(body: unknown, status: number): string {
  if (isRecord(body)) {
    const err = body.error;
    if (isRecord(err) && typeof err.code === "string" && err.code.length > 0) return err.code;
    if (typeof body.code === "string" && body.code.length > 0) return body.code;
  }
  return `HTTP_${status}`;
}

function responseMessageFromBody(body: unknown, status: number): string {
  let raw = "";
  if (isRecord(body)) {
    const err = body.error;
    if (isRecord(err) && typeof err.message === "string") raw = err.message;
    else if (typeof body.message === "string") raw = body.message;
    else if (typeof err === "string") raw = err;
  } else if (typeof body === "string") {
    raw = body;
  }
  return redactString(raw.length > 0 ? raw : `HTTP ${status}`);
}

async function parseFetchResponse(res: Response): Promise<ProductResponse> {
  const status = res.status;
  if (status >= 300 && status < 400) {
    return failure("HTTP_0", `Redirect blocked (HTTP ${status}).`);
  }
  let text = "";
  try {
    text = await res.text();
  } catch (error) {
    return failure("HTTP_0", error instanceof Error ? error.message : "Response body could not be read.");
  }
  const body = parseBodyText(text, res.headers.get("content-type") ?? "");
  const ok = status >= 200 && status < 300;
  return {
    ok,
    status,
    body,
    code: responseCodeFromBody(body, status),
    message: responseMessageFromBody(body, status),
  };
}

async function performHttp(
  baseUrl: string,
  method: string,
  fullPath: string,
  body: unknown,
  token: string | null,
): Promise<ProductResponse> {
  const headers: Record<string, string> = { accept: "application/json" };
  if (token !== null) headers.authorization = `Bearer ${token}`;
  const init: RequestInit = {
    method,
    headers,
    redirect: "manual",
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  };
  if (method !== "GET" && method !== "HEAD" && body !== undefined) {
    headers["content-type"] = "application/json";
    init.body = JSON.stringify(body);
  }
  let res: Response;
  try {
    res = await fetch(`${baseUrl}${fullPath}`, init);
  } catch (error) {
    return failure("HTTP_0", error instanceof Error ? error.message : "Network request failed.");
  }
  return parseFetchResponse(res);
}

type LoginOutcome =
  | { ok: true; token: string }
  | { ok: false; response: ProductResponse };

function clearToken(state: ClientState): void {
  if (state.tokenCache && state.cacheKey) {
    const cached = state.tokenCache.get(state.cacheKey);
    if (!cached || cached.token === state.token) state.tokenCache.delete(state.cacheKey);
  }
  state.token = null;
  state.tokenObtainedAt = null;
}

async function loginForState(state: ClientState): Promise<LoginOutcome> {
  const entry = identityEntry(state.identity);
  const secret = readSecret(entry.passwordKey);
  if (secret === null) {
    return {
      ok: false,
      response: failure("MISSING_CREDENTIAL", `Missing server credential: ${entry.passwordKey}.`),
    };
  }
  const email = identityEmail(state.identity);
  const loginPlane: ApiPlane = entry.loginEdge;
  const loginPath = `/api/v1/${entry.loginEdge}/auth/login`;
  const loginRes = await performHttp(
    apiBase(loginPlane),
    "POST",
    loginPath,
    { identifier: email, password: secret },
    null,
  );
  if (!loginRes.ok) return { ok: false, response: loginRes };

  const loginBody = isRecord(loginRes.body) ? loginRes.body : null;
  if (loginBody && loginBody.mfaRequired === true) {
    return {
      ok: false,
      response: {
        ok: false,
        status: loginRes.status,
        body: loginRes.body,
        code: "MFA_REQUIRED",
        message: "MFA is required for this account.",
      },
    };
  }
  const data = loginBody && isRecord(loginBody.data) ? loginBody.data : null;
  const token = data && typeof data.token === "string" ? data.token : loginBody?.token;
  if (typeof token !== "string" || token.length === 0) {
    return {
      ok: false,
      response: {
        ok: false,
        status: loginRes.status,
        body: loginRes.body,
        code: loginRes.code ?? "LOGIN_FAILED",
        message: "Login did not return a session token.",
      },
    };
  }
  state.token = token;
  state.tokenObtainedAt = Date.now();
  if (state.tokenCache && state.cacheKey) {
    state.tokenCache.set(state.cacheKey, { token, obtainedAt: state.tokenObtainedAt });
  }
  return { ok: true, token };
}

async function ensureSession(state: ClientState, force = false): Promise<LoginOutcome> {
  if (!force && typeof state.token === "string" && state.token.length > 0) {
    return { ok: true, token: state.token };
  }
  clearToken(state);
  return loginForState(state);
}

async function request(
  state: ClientState,
  plane: ApiPlane,
  method: string,
  fullPath: string,
  opts: ProductRequestOptions = {},
): Promise<ProductResponse> {
  const upper = typeof method === "string" ? method.toUpperCase() : "";
  if (state.readOnly && upper !== "GET" && upper !== "HEAD") {
    return failure("READ_ONLY_VIOLATION", `Read-only ProductClient cannot send ${upper || "this method"}.`);
  }
  if (!ALLOWED_METHODS.has(upper)) {
    return failure("INVALID_METHOD", "Unsupported HTTP method.");
  }
  if (plane !== "admin" && plane !== "merchant" && plane !== "checkout") {
    return failure("INVALID_PLANE", "Unknown edge plane.");
  }
  const problem = pathProblem(fullPath);
  if (problem !== null) return failure("INVALID_PATH", problem);

  const session = await ensureSession(state);
  if (!session.ok) return session.response;

  let res = await performHttp(apiBase(plane), upper, fullPath, opts.body, session.token);
  if (res.status === 401) {
    clearToken(state);
    const retried = await ensureSession(state, true);
    if (!retried.ok) return retried.response;
    res = await performHttp(apiBase(plane), upper, fullPath, opts.body, retried.token);
  }
  return res;
}

function portalOrigin(kind: PortalKind): string | null {
  try {
    return new URL(portalBase(kind)).origin;
  } catch {
    return null;
  }
}

export class ProductClient {
  readonly identity: Identity;
  readonly readOnly: boolean;
  private readonly state: ClientState;

  constructor(options: ProductClientOptions) {
    if (!options || typeof options !== "object") {
      throw new TypeError("ProductClient options are required.");
    }
    if (!isIdentity(options.identity)) {
      throw new TypeError("Unknown ProductClient identity.");
    }
    this.identity = options.identity;
    this.readOnly = options.readOnly === true;
    const entry = identityEntry(options.identity);
    const tokenCache = options.tokenCache ?? null;
    const cacheKey = tokenCache
      ? `${options.identity}|${entry.loginEdge}|${apiBase(entry.loginEdge)}|${identityEmail(options.identity)}`
      : null;
    let token: string | null = null;
    let tokenObtainedAt: number | null = null;
    if (tokenCache && cacheKey) {
      const cached = tokenCache.get(cacheKey);
      if (cached && Date.now() - cached.obtainedAt < TOKEN_CACHE_TTL_MS && cached.token) {
        token = cached.token;
        tokenObtainedAt = cached.obtainedAt;
      } else if (cached) {
        tokenCache.delete(cacheKey);
      }
    }
    this.state = {
      identity: options.identity,
      readOnly: this.readOnly,
      token,
      tokenObtainedAt,
      tokenCache,
      cacheKey,
    };
  }

  async adminGet(path: string): Promise<ProductResponse> {
    return request(this.state, "admin", "GET", helperPath("/api/v1/admin", path));
  }

  async adminPost(path: string, body: unknown): Promise<ProductResponse> {
    return request(this.state, "admin", "POST", helperPath("/api/v1/admin", path), { body });
  }

  async merchantGet(path: string): Promise<ProductResponse> {
    return request(this.state, "merchant", "GET", helperPath("/api/v1/merchant", path));
  }

  async merchantPost(path: string, body: unknown): Promise<ProductResponse> {
    return request(this.state, "merchant", "POST", helperPath("/api/v1/merchant", path), { body });
  }

  async checkoutGet(path: string): Promise<ProductResponse> {
    return request(this.state, "checkout", "GET", helperPath("/api/v1", path));
  }

  async checkoutPost(path: string, body: unknown): Promise<ProductResponse> {
    return request(this.state, "checkout", "POST", helperPath("/api/v1", path), { body });
  }

  async operatorGet(path: string): Promise<ProductResponse> {
    return this.adminGet(path);
  }

  async operatorPost(path: string, body: unknown): Promise<ProductResponse> {
    return request(this.state, "admin", "POST", helperPath("/api/v1/admin", path), { body });
  }

  async edgeGet(plane: ApiPlane, fullPath: string): Promise<ProductResponse> {
    if (plane !== "admin" && plane !== "merchant" && plane !== "checkout") {
      return failure("INVALID_PLANE", "Unknown edge plane.");
    }
    return request(this.state, plane, "GET", fullPath);
  }

  async healthGet(plane: ApiPlane): Promise<ProductResponse> {
    if (plane !== "admin" && plane !== "merchant" && plane !== "checkout") {
      return failure("INVALID_PLANE", "Unknown edge plane.");
    }
    return performHttp(apiBase(plane), "GET", "/health", undefined, null);
  }

  async publicGet(
    url: string,
    opts?: { allowLoopbackSelfSigned?: boolean },
  ): Promise<ProductResponse> {
    if (typeof url !== "string" || url.trim().length === 0) {
      return failure("INVALID_URL", "URL must be a non-empty string.");
    }
    let parsed: URL;
    try {
      parsed = new URL(url);
    } catch {
      return failure("INVALID_URL", "URL is invalid.");
    }
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
      return failure("INVALID_URL", "URL must use http or https.");
    }
    if (parsed.username || parsed.password) {
      return failure("INVALID_URL", "URL must not contain credentials.");
    }
    const allowed = new Set(
      [portalOrigin("admin"), portalOrigin("merchant"), portalOrigin("checkout"), portalOrigin("fakeRails")]
        .filter((value): value is string => value !== null),
    );
    if (!allowed.has(parsed.origin)) {
      return failure("PUBLIC_URL_NOT_ALLOWED", "URL origin is not a configured portal origin.");
    }
    const allowLoopbackSelfSigned =
      opts?.allowLoopbackSelfSigned === true &&
      parsed.protocol === "https:" &&
      parsed.hostname === "127.0.0.1" &&
      parsed.port === "8447";
    const init: RequestInit & { tls?: { rejectUnauthorized: boolean } } = {
      method: "GET",
      headers: { accept: "text/html,application/xhtml+xml,application/json;q=0.9,*/*;q=0.8" },
      redirect: "manual",
      signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    };
    if (allowLoopbackSelfSigned) init.tls = { rejectUnauthorized: false };
    try {
      const res = await fetch(parsed.toString(), init);
      return await parseFetchResponse(res);
    } catch (error) {
      return failure("HTTP_0", error instanceof Error ? error.message : "Public request failed.");
    }
  }
}

export function createReadOnlyClients(options: { readOnly: true; tokenCache?: SessionTokenCache }): VerifierClients {
  if (options?.readOnly !== true) {
    throw new Error("createReadOnlyClients requires readOnly: true.");
  }
  const tokenCache = options.tokenCache;
  return {
    verifier: new ProductClient({ readOnly: true, identity: "verifier", tokenCache }),
    datalab: new ProductClient({ readOnly: true, identity: "datalab", tokenCache }),
    operator: new ProductClient({ readOnly: true, identity: "operator", tokenCache }),
    caseBOwner: new ProductClient({ readOnly: true, identity: "caseBOwner", tokenCache }),
  };
}

/** Server-side clients reuse valid product session tokens instead of burning admin sign-in limits. */
export function createServerReadOnlyClients(): VerifierClients {
  return createReadOnlyClients({ readOnly: true, tokenCache: SERVER_SESSION_TOKEN_CACHE });
}
