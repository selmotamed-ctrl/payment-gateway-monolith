import fs from "node:fs";
import path from "node:path";
import { AREAS, SCREENS, getCatalogSummary } from "../catalog/l5/index.ts";
import { HttpError, errorJson, json, readJsonBody, securityHeaders } from "./http.ts";
import { redactString } from "./redact.ts";
import {
  bindGuard,
  checkOrigin,
  cookieHeader,
  getOrCreateSession,
  requireCsrf,
  requireSession,
  requestHostAllowed,
} from "./session.ts";
import { UatStore } from "./store.ts";
import { handleDatalabRequest } from "./routes/datalab.ts";
import { handleVerifyRequest } from "./routes/verify.ts";
import { handleV3DatalabRequest } from "./routes/v3-datalab.ts";
import { handleV3RunnersRequest } from "./routes/v3-runners.ts";
import { handleV3StateRequest } from "./routes/v3-state.ts";

export interface UatServerOptions {
  port?: number;
  hostname?: string;
  dbPath?: string;
  distDir?: string;
}

export interface UatServerInstance {
  server: ReturnType<typeof Bun.serve>;
  store: UatStore;
  url: string;
  stop: () => void;
}

const MIME_TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".webp": "image/webp",
  ".ico": "image/x-icon",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
  ".map": "application/json; charset=utf-8",
};

export function resolveDbPath(explicit?: string): string {
  const candidates = [explicit, process.env.UAT_DB_PATH, "/var/lib/pg-uat/uat-studio.sqlite"];
  for (const candidate of candidates) {
    if (typeof candidate === "string" && candidate.trim().length > 0) {
      return candidate.trim();
    }
  }
  return "/var/lib/pg-uat/uat-studio.sqlite";
}

function textResponse(status: number, text: string): Response {
  return new Response(text, {
    status,
    headers: securityHeaders({ "Content-Type": "text/plain; charset=utf-8" }),
  });
}

function serveStatic(req: Request, pathname: string, distDir: string): Response {
  const resolvedDist = path.resolve(distDir);
  if (pathname === "/favicon.ico") {
    return new Response(null, { status: 204, headers: securityHeaders() });
  }
  if (pathname.includes("\0")) return textResponse(400, "Bad Request");

  let decoded: string;
  try {
    decoded = decodeURIComponent(pathname);
  } catch {
    return textResponse(400, "Bad Request");
  }
  if (decoded.includes("\0") || decoded.includes("\\")) {
    return textResponse(400, "Bad Request");
  }
  const segments = decoded.split("/");
  if (segments.some((segment) => segment === "..")) {
    return textResponse(400, "Bad Request");
  }

  const relativePath = decoded.replace(/^\/+/, "") || "index.html";
  const candidate = path.resolve(resolvedDist, relativePath);
  const distPrefix = resolvedDist.endsWith(path.sep)
    ? resolvedDist
    : `${resolvedDist}${path.sep}`;
  if (candidate !== resolvedDist && !candidate.startsWith(distPrefix)) {
    return textResponse(403, "Forbidden");
  }

  let fileToServe: string | null = null;
  if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) {
    fileToServe = candidate;
  } else {
    const ext = path.extname(relativePath).toLowerCase();
    if (!ext || ext === ".html") {
      const indexFile = path.join(resolvedDist, "index.html");
      if (fs.existsSync(indexFile) && fs.statSync(indexFile).isFile()) {
        fileToServe = indexFile;
      }
    }
  }

  if (!fileToServe) {
    const indexFile = path.join(resolvedDist, "index.html");
    if (!fs.existsSync(indexFile) || !fs.statSync(indexFile).isFile()) {
      return errorJson(req, 503, "UAT_SPA_NOT_BUILT", "Run bun run build first.");
    }
    return textResponse(404, "Not Found");
  }

  const ext = path.extname(fileToServe).toLowerCase();
  const headers = securityHeaders({
    "Content-Type": MIME_TYPES[ext] ?? "application/octet-stream",
  });
  if (req.method.toUpperCase() === "HEAD") {
    return new Response(null, { status: 200, headers });
  }
  return new Response(Bun.file(fileToServe), { status: 200, headers });
}

export function createUatServer(options: UatServerOptions = {}): UatServerInstance {
  const port =
    options.port !== undefined
      ? options.port
      : Number(process.env.UAT_PORT || process.env.PORT || 5299);
  const hostname = options.hostname ?? (process.env.UAT_HOST || "127.0.0.1");
  const guard = bindGuard(hostname);
  if (!guard.ok) throw new Error(guard.message);

  const resolvedDbPath = resolveDbPath(options.dbPath);
  const distDir = options.distDir ?? path.join(process.cwd(), "dist");
  const store = new UatStore(resolvedDbPath);

  const handleApi = async (
    req: Request,
    method: string,
    pathname: string,
    url: URL,
  ): Promise<Response> => {
    if (!requestHostAllowed(req)) {
      return errorJson(req, 421, "UAT_HOST_NOT_ALLOWED", "Host is not allowed.");
    }

    if (method === "GET" && pathname === "/api/health") {
      return json(req, {
        ok: true,
        service: "uat-studio",
        version: "2.0.0",
        now: new Date().toISOString(),
        dbPath: resolvedDbPath,
        schemaVersion: store.schemaVersion,
        summary: getCatalogSummary(),
      });
    }

    const unsafe = method !== "GET" && method !== "HEAD" && method !== "OPTIONS";
    if (unsafe && !checkOrigin(req)) {
      return errorJson(req, 403, "UAT_ORIGIN_FORBIDDEN", "Cross-site request forbidden.");
    }

    if (method === "GET" && pathname === "/api/bootstrap") {
      const { session } = getOrCreateSession(req, store);
      store.touchSession(session.id);
      const response = json(req, {
        csrfToken: session.csrfToken,
        locale: "en",
        progress: store.getProgress(session.id),
        summary: getCatalogSummary(),
      });
      response.headers.append("Set-Cookie", cookieHeader(session.id));
      return response;
    }

    const session = requireSession(req, store);
    if (!session) {
      return errorJson(req, 401, "UAT_SESSION_REQUIRED", "Open the UAT Studio page first.");
    }
    if (unsafe && !requireCsrf(req, session)) {
      return errorJson(req, 403, "UAT_CSRF_INVALID", "Missing or invalid CSRF token.");
    }

    if (method === "GET" && pathname === "/api/catalog") {
      return json(req, {
        summary: getCatalogSummary(),
        screens: SCREENS.map(({ id, path: screenPath, title, wallCaption }) => ({
          id,
          path: screenPath,
          title,
          wallCaption,
        })),
        areas: AREAS.map(({ id, path: areaPath, title }) => ({ id, path: areaPath, title })),
      });
    }

    if (method === "GET" && pathname === "/api/progress") {
      return json(req, store.getProgress(session.id));
    }

    if (method === "POST" && pathname === "/api/progress/visit") {
      const body = await readJsonBody(req);
      if (typeof body !== "object" || body === null || Array.isArray(body)) {
        return errorJson(
          req,
          400,
          "INVALID_REQUEST",
          "Request body must be a JSON object with screenId.",
        );
      }
      const rawScreenId = (body as Record<string, unknown>).screenId;
      if (typeof rawScreenId !== "string") {
        return errorJson(req, 400, "INVALID_REQUEST", "screenId must be a string of 1 to 120 characters.");
      }
      const screenId = rawScreenId.trim();
      if (screenId.length < 1 || screenId.length > 120) {
        return errorJson(req, 400, "INVALID_REQUEST", "screenId must be a string of 1 to 120 characters.");
      }
      store.visit(session.id, screenId, new Date().toISOString());
      return json(req, { ok: true });
    }

    if (method === "POST" && pathname === "/api/progress/reset") {
      store.resetProgress(session.id);
      return json(req, { ok: true });
    }

    const datalabResponse = await handleDatalabRequest(
      req,
      method,
      pathname,
      url,
      session,
      store,
    );
    if (datalabResponse) return datalabResponse;

    const verifyResponse = await handleVerifyRequest(req, method, pathname, session, store);
    if (verifyResponse) return verifyResponse;

    const v3DatalabResponse = await handleV3DatalabRequest(
      req,
      method,
      pathname,
      url,
      session,
      store,
    );
    if (v3DatalabResponse) return v3DatalabResponse;

    const v3RunnersResponse = await handleV3RunnersRequest(
      req,
      method,
      pathname,
      url,
      session,
      store,
    );
    if (v3RunnersResponse) return v3RunnersResponse;

    const v3StateResponse = await handleV3StateRequest(
      req,
      method,
      pathname,
      url,
      session,
      store,
    );
    if (v3StateResponse) return v3StateResponse;

    return errorJson(req, 404, "NOT_FOUND", `No API route matches ${method} ${pathname}`);
  };

  const handleRequest = async (req: Request): Promise<Response> => {
    const startedAt = performance.now();
    const method = req.method.toUpperCase();
    const url = new URL(req.url);
    const pathname = url.pathname;
    let response: Response;
    try {
      if (pathname === "/api" || pathname.startsWith("/api/")) {
        response = await handleApi(req, method, pathname, url);
      } else if (method === "GET" || method === "HEAD") {
        response = serveStatic(req, pathname, distDir);
      } else {
        response = errorJson(req, 405, "METHOD_NOT_ALLOWED", `Method ${method} not allowed.`);
      }
    } catch (error) {
      if (error instanceof HttpError) {
        response = errorJson(req, error.status, error.code, error.message, error.details);
      } else {
        response = errorJson(req, 500, "INTERNAL_ERROR", "Internal server error.");
      }
    }
    const durationMs = performance.now() - startedAt;
    const logPath = redactString(`${pathname}${url.search}`);
    console.log(`${method} ${logPath} -> ${response.status} ${durationMs.toFixed(1)}ms`);
    return response;
  };

  const server = Bun.serve({
    port,
    hostname,
    fetch: handleRequest,
  });
  const url = `http://${hostname.includes(":") ? `[${hostname}]` : hostname}:${server.port}`;

  return {
    server,
    store,
    url,
    stop: () => {
      server.stop(true);
      store.close();
    },
  };
}

function main(): void {
  const hostname = process.env.UAT_HOST?.trim() || "127.0.0.1";
  const guard = bindGuard(hostname);
  if (!guard.ok) {
    console.error(guard.message);
    process.exit(2);
  }
  let instance: UatServerInstance;
  try {
    instance = createUatServer();
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(1);
  }
  console.log(`[UAT Studio] Listening on ${instance.url} (DB: ${instance.store.dbPath})`);
  const shutdown = () => {
    console.log("\n[UAT Studio] Shutting down...");
    instance.stop();
    process.exit(0);
  };
  process.on("SIGINT", shutdown);
  process.on("SIGTERM", shutdown);
}

if (import.meta.main) main();
