import fs from "node:fs";
import path from "node:path";
import {
  ALL_STEPS,
  DATA_LAB_ACTIONS,
  EVOLUTION_COVERAGE,
  KNOWN_BUGS,
  PORTAL_ROUTE_COVERAGE,
  RUST_DEVIATIONS,
  SAFEGUARD_COVERAGE,
  STEP_BY_ID,
  STORY_ACTS,
  TRANSCRIPT_COVERAGE,
  WORKER_COVERAGE,
  getCatalogSummary,
} from "../catalog/index.ts";
import type { UatStep } from "../catalog/types.ts";
import { executeDataAction } from "./dataControl.ts";
import {
  REPO_ROOT,
  UAT_ROOT,
  UatStore,
  mergeStackUrls,
  type CreateDefectInput,
  type CreateRunInput,
  type RunSnapshot,
  type StackUrls,
  type UpdateDefectInput,
  type UpdateRunInput,
  type UpsertStepResultInput,
} from "./db.ts";
import {
  compareRunsParity,
  computeRunMetrics,
  renderDefectsCsv,
  renderMarkdownSignOffReport,
} from "./parityRunner.ts";
import { probeStack } from "./stackProbe.ts";

export interface UatServerOptions {
  port?: number;
  hostname?: string;
  dbPath?: string;
  distDir?: string;
  repoRoot?: string;
}

export interface UatServerInstance {
  server: ReturnType<typeof Bun.serve>;
  store: UatStore;
  url: string;
  stop: () => void;
}

const LOCALHOST_ORIGIN_RE = /^https?:\/\/(localhost|127\.0\.0\.1|\[::1\])(:\d+)?$/i;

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

function lookupStep(stepId: string): UatStep | undefined {
  const index = STEP_BY_ID as
    | ReadonlyMap<string, UatStep>
    | Readonly<Record<string, UatStep>>;
  if (index instanceof Map) {
    return index.get(stepId);
  }
  const direct = (index as Readonly<Record<string, UatStep>>)[stepId];
  if (direct) return direct;
  return ALL_STEPS.find((s) => s.id === stepId);
}

function buildCorsHeaders(req: Request): Headers {
  const headers = new Headers();
  const origin = req.headers.get("origin");
  if (origin && LOCALHOST_ORIGIN_RE.test(origin)) {
    headers.set("Access-Control-Allow-Origin", origin);
    headers.set("Vary", "Origin");
    headers.set("Access-Control-Allow-Methods", "GET, POST, PUT, PATCH, DELETE, OPTIONS");
    headers.set("Access-Control-Allow-Headers", "Content-Type, Authorization");
  }
  headers.set("X-Content-Type-Options", "nosniff");
  headers.set("Referrer-Policy", "same-origin");
  return headers;
}

function jsonResponse(
  req: Request,
  data: unknown,
  status = 200,
  extraHeaders?: Record<string, string>,
): Response {
  const headers = buildCorsHeaders(req);
  headers.set("Content-Type", "application/json; charset=utf-8");
  if (extraHeaders) {
    for (const [k, v] of Object.entries(extraHeaders)) {
      headers.set(k, v);
    }
  }
  return new Response(JSON.stringify(data), { status, headers });
}

function errorResponse(
  req: Request,
  status: number,
  code: string,
  error: string,
  extra?: Record<string, unknown>,
): Response {
  return jsonResponse(req, { error, code, ...(extra ?? {}) }, status);
}

async function readJsonBody<T = Record<string, unknown>>(req: Request): Promise<T | null> {
  const text = await req.text();
  if (!text.trim()) return {} as T;
  try {
    const parsed = JSON.parse(text);
    if (parsed === null || typeof parsed !== "object") return null;
    return parsed as T;
  } catch {
    return null;
  }
}

function safeDecodeParam(raw: string): string | null {
  try {
    return decodeURIComponent(raw);
  } catch {
    return null;
  }
}

function safeFileSlug(raw: string): string {
  return raw.replace(/[^a-zA-Z0-9._-]/g, "_").slice(0, 80) || "run";
}

function serveStaticAsset(req: Request, pathname: string, distDir: string): Response {
  const resolvedDist = path.resolve(distDir);
  const headers = buildCorsHeaders(req);

  if (pathname.includes("\0")) {
    return new Response("Bad Request", { status: 400, headers });
  }

  let decodedPath: string;
  try {
    decodedPath = decodeURIComponent(pathname);
  } catch {
    return new Response("Bad Request", { status: 400, headers });
  }

  const relativePath = decodedPath.replace(/^\/+/, "") || "index.html";
  const candidate = path.resolve(resolvedDist, relativePath);

  // Path traversal guard: candidate must stay strictly inside resolvedDist
  const distPrefix = resolvedDist.endsWith(path.sep)
    ? resolvedDist
    : `${resolvedDist}${path.sep}`;
  if (candidate !== resolvedDist && !candidate.startsWith(distPrefix)) {
    return new Response("Forbidden", { status: 403, headers });
  }

  let fileToServe: string | null = null;
  if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) {
    fileToServe = candidate;
  } else {
    // SPA fallback for client-side routes (only when not requesting an obvious missing static file extension)
    const ext = path.extname(relativePath);
    if (!ext || ext === ".html") {
      const indexFile = path.join(resolvedDist, "index.html");
      if (fs.existsSync(indexFile) && fs.statSync(indexFile).isFile()) {
        fileToServe = indexFile;
      }
    }
  }

  if (!fileToServe) {
    if (!fs.existsSync(path.join(resolvedDist, "index.html"))) {
      headers.set("Content-Type", "text/plain; charset=utf-8");
      return new Response(
        "UAT Studio frontend bundle not built yet. Run `bun run build` in uat-studio/.",
        { status: 503, headers },
      );
    }
    return new Response("Not Found", { status: 404, headers });
  }

  const ext = path.extname(fileToServe).toLowerCase();
  const contentType = MIME_TYPES[ext] ?? "application/octet-stream";
  headers.set("Content-Type", contentType);
  if (ext !== ".html") {
    headers.set("Cache-Control", "public, max-age=300");
  } else {
    headers.set("Cache-Control", "no-cache");
  }

  if (req.method === "HEAD") {
    return new Response(null, { status: 200, headers });
  }
  return new Response(Bun.file(fileToServe), { status: 200, headers });
}

export function createUatServer(options: UatServerOptions = {}): UatServerInstance {
  const port =
    options.port !== undefined
      ? options.port
      : Number(process.env.UAT_PORT || process.env.PORT || 5299);
  const hostname = options.hostname ?? process.env.UAT_HOST ?? "127.0.0.1";
  const distDir = options.distDir ?? path.join(UAT_ROOT, "dist");
  const repoRoot = options.repoRoot ?? REPO_ROOT;
  const store = new UatStore(options.dbPath);

  const handleRequest = async (req: Request): Promise<Response> => {
    const url = new URL(req.url);
    const pathname = url.pathname;
    const method = req.method.toUpperCase();

    // CORS preflight
    if (method === "OPTIONS") {
      return new Response(null, { status: 204, headers: buildCorsHeaders(req) });
    }

    // ── API Routes ──────────────────────────────────────────────────────────
    if (pathname === "/api" || pathname.startsWith("/api/")) {
      try {
        // GET /api/health
        if (method === "GET" && pathname === "/api/health") {
          return jsonResponse(req, {
            ok: true,
            service: "uat-studio",
            version: "1.0.0",
            now: new Date().toISOString(),
            dbPath: store.dbPath,
            catalogSummary: getCatalogSummary(),
          });
        }

        // GET /api/catalog
        if (method === "GET" && pathname === "/api/catalog") {
          return jsonResponse(req, {
            summary: getCatalogSummary(),
            acts: STORY_ACTS,
            dataActions: DATA_LAB_ACTIONS,
            evolution: EVOLUTION_COVERAGE,
            coverage: {
              workers: WORKER_COVERAGE,
              routes: PORTAL_ROUTE_COVERAGE,
              transcripts: TRANSCRIPT_COVERAGE,
              safeguards: SAFEGUARD_COVERAGE,
              knownBugs: KNOWN_BUGS,
              rustDeviations: RUST_DEVIATIONS,
              evolution: EVOLUTION_COVERAGE,
            },
          });
        }

        // GET /api/compare?runA=&runB=
        if (method === "GET" && pathname === "/api/compare") {
          const runA = url.searchParams.get("runA")?.trim() ?? "";
          const runB = url.searchParams.get("runB")?.trim() ?? "";
          if (!runA || !runB) {
            return errorResponse(
              req,
              400,
              "MISSING_COMPARE_PARAMS",
              "Query parameters 'runA' and 'runB' are required.",
            );
          }
          const comparison = compareRunsParity(store, runA, runB);
          if (!comparison) {
            return errorResponse(
              req,
              404,
              "RUN_NOT_FOUND",
              "One or both runs specified for parity comparison were not found.",
            );
          }
          return jsonResponse(req, { comparison });
        }

        // GET /api/runs
        if (method === "GET" && pathname === "/api/runs") {
          return jsonResponse(req, { runs: store.listRuns() });
        }

        // POST /api/runs
        if (method === "POST" && pathname === "/api/runs") {
          const body = await readJsonBody<CreateRunInput>(req);
          if (!body) {
            return errorResponse(req, 400, "INVALID_JSON", "Request body must be valid JSON.");
          }
          if (typeof body.name !== "string" || !body.name.trim()) {
            return errorResponse(req, 400, "VALIDATION_ERROR", "Field 'name' is required.");
          }
          const run = store.createRun(body);
          return jsonResponse(req, { run }, 201);
        }

        // POST /api/runs/import
        if (method === "POST" && pathname === "/api/runs/import") {
          const body = await readJsonBody<
            | RunSnapshot
            | { snapshot?: RunSnapshot; name?: string; testerName?: string }
          >(req);
          if (!body) {
            return errorResponse(req, 400, "INVALID_JSON", "Request body must be valid JSON.");
          }

          const wrapped = body as { snapshot?: RunSnapshot; name?: string; testerName?: string };
          const snapshot: RunSnapshot | undefined = wrapped.snapshot
            ? wrapped.snapshot
            : (body as RunSnapshot);

          if (!snapshot || !snapshot.run || typeof snapshot.run.name !== "string") {
            return errorResponse(
              req,
              400,
              "INVALID_SNAPSHOT",
              "Import payload must contain a valid exported run snapshot with 'run.name'.",
            );
          }

          const run = store.importRunSnapshot(snapshot, {
            name: wrapped.snapshot ? wrapped.name : undefined,
            testerName: wrapped.snapshot ? wrapped.testerName : undefined,
          });
          return jsonResponse(req, { run }, 201);
        }

        // /api/defects/:defectId
        const defectMatch = pathname.match(/^\/api\/defects\/([^/]+)$/);
        if (defectMatch) {
          const defectId = safeDecodeParam(defectMatch[1]!);
          if (!defectId) {
            return errorResponse(req, 400, "INVALID_ID", "Malformed defect ID.");
          }

          if (method === "PATCH") {
            const body = await readJsonBody<UpdateDefectInput>(req);
            if (!body) {
              return errorResponse(req, 400, "INVALID_JSON", "Request body must be valid JSON.");
            }
            const defect = store.updateDefect(defectId, body);
            if (!defect) {
              return errorResponse(req, 404, "DEFECT_NOT_FOUND", `Defect '${defectId}' not found.`);
            }
            return jsonResponse(req, { defect });
          }

          if (method === "DELETE") {
            const deleted = store.deleteDefect(defectId);
            if (!deleted) {
              return errorResponse(req, 404, "DEFECT_NOT_FOUND", `Defect '${defectId}' not found.`);
            }
            return jsonResponse(req, { deleted: true, id: defectId });
          }
        }

        // /api/runs/:id
        const runMatch = pathname.match(/^\/api\/runs\/([^/]+)$/);
        if (runMatch) {
          const runId = safeDecodeParam(runMatch[1]!);
          if (!runId) {
            return errorResponse(req, 400, "INVALID_ID", "Malformed run ID.");
          }

          if (method === "GET") {
            const run = store.getRun(runId);
            if (!run) {
              return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);
            }
            return jsonResponse(req, { run });
          }

          if (method === "PATCH") {
            const body = await readJsonBody<UpdateRunInput>(req);
            if (!body) {
              return errorResponse(req, 400, "INVALID_JSON", "Request body must be valid JSON.");
            }
            const run = store.updateRun(runId, body);
            if (!run) {
              return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);
            }
            return jsonResponse(req, { run });
          }

          if (method === "DELETE") {
            const deleted = store.deleteRun(runId);
            if (!deleted) {
              return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);
            }
            return jsonResponse(req, { deleted: true, id: runId });
          }
        }

        // GET /api/runs/:id/progress
        const progressMatch = pathname.match(/^\/api\/runs\/([^/]+)\/progress$/);
        if (progressMatch && method === "GET") {
          const runId = safeDecodeParam(progressMatch[1]!);
          if (!runId) return errorResponse(req, 400, "INVALID_ID", "Malformed run ID.");
          const run = store.getRun(runId);
          if (!run) return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);

          return jsonResponse(req, {
            run,
            stepResults: store.listStepResults(runId),
            checkResults: store.listCheckResults(runId),
            defects: store.listDefects(runId),
            metrics: computeRunMetrics(store, runId),
          });
        }

        // PUT /api/runs/:id/steps/:stepId
        const stepMatch = pathname.match(/^\/api\/runs\/([^/]+)\/steps\/([^/]+)$/);
        if (stepMatch && method === "PUT") {
          const runId = safeDecodeParam(stepMatch[1]!);
          const stepId = safeDecodeParam(stepMatch[2]!);
          if (!runId || !stepId) {
            return errorResponse(req, 400, "INVALID_ID", "Malformed run ID or step ID.");
          }
          const run = store.getRun(runId);
          if (!run) return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);
          if (!lookupStep(stepId)) {
            return errorResponse(req, 404, "STEP_NOT_FOUND", `Step '${stepId}' not found in catalog.`);
          }

          const body = await readJsonBody<UpsertStepResultInput>(req);
          if (!body) {
            return errorResponse(req, 400, "INVALID_JSON", "Request body must be valid JSON.");
          }

          const stepResult = store.upsertStepResult(runId, stepId, body);
          const metrics = computeRunMetrics(store, runId);
          return jsonResponse(req, { stepResult, metrics });
        }

        // POST /api/runs/:id/steps/:stepId/checks/bulk
        const bulkChecksMatch = pathname.match(
          /^\/api\/runs\/([^/]+)\/steps\/([^/]+)\/checks\/bulk$/,
        );
        if (bulkChecksMatch && method === "POST") {
          const runId = safeDecodeParam(bulkChecksMatch[1]!);
          const stepId = safeDecodeParam(bulkChecksMatch[2]!);
          if (!runId || !stepId) {
            return errorResponse(req, 400, "INVALID_ID", "Malformed run ID or step ID.");
          }
          const run = store.getRun(runId);
          if (!run) return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);
          const step = lookupStep(stepId);
          if (!step) {
            return errorResponse(req, 404, "STEP_NOT_FOUND", `Step '${stepId}' not found in catalog.`);
          }

          const body = await readJsonBody<{ checked?: boolean; checkIds?: string[] }>(req);
          if (!body || typeof body.checked !== "boolean") {
            return errorResponse(
              req,
              400,
              "VALIDATION_ERROR",
              "Boolean field 'checked' is required.",
            );
          }

          const validStepCheckIds = new Set(step.checks.map((c) => c.id));
          const targetIds =
            Array.isArray(body.checkIds) && body.checkIds.length > 0
              ? body.checkIds.filter((id) => typeof id === "string" && validStepCheckIds.has(id))
              : step.checks.map((c) => c.id);

          const checkResults = store.bulkSetChecks(runId, stepId, targetIds, body.checked);
          const metrics = computeRunMetrics(store, runId);
          return jsonResponse(req, { checkResults, metrics });
        }

        // PUT /api/runs/:id/steps/:stepId/checks/:checkId
        const singleCheckMatch = pathname.match(
          /^\/api\/runs\/([^/]+)\/steps\/([^/]+)\/checks\/([^/]+)$/,
        );
        if (singleCheckMatch && method === "PUT") {
          const runId = safeDecodeParam(singleCheckMatch[1]!);
          const stepId = safeDecodeParam(singleCheckMatch[2]!);
          const checkId = safeDecodeParam(singleCheckMatch[3]!);
          if (!runId || !stepId || !checkId) {
            return errorResponse(req, 400, "INVALID_ID", "Malformed run, step, or check ID.");
          }
          const run = store.getRun(runId);
          if (!run) return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);
          const step = lookupStep(stepId);
          if (!step) {
            return errorResponse(req, 404, "STEP_NOT_FOUND", `Step '${stepId}' not found in catalog.`);
          }

          const body = await readJsonBody<{ checked?: boolean }>(req);
          if (!body || typeof body.checked !== "boolean") {
            return errorResponse(
              req,
              400,
              "VALIDATION_ERROR",
              "Boolean field 'checked' is required.",
            );
          }

          const checkResult = store.setCheckResult(runId, stepId, checkId, body.checked);
          const metrics = computeRunMetrics(store, runId);
          return jsonResponse(req, { checkResult, metrics });
        }

        // GET / POST /api/runs/:id/defects
        const runDefectsMatch = pathname.match(/^\/api\/runs\/([^/]+)\/defects$/);
        if (runDefectsMatch) {
          const runId = safeDecodeParam(runDefectsMatch[1]!);
          if (!runId) return errorResponse(req, 400, "INVALID_ID", "Malformed run ID.");
          const run = store.getRun(runId);
          if (!run) return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);

          if (method === "GET") {
            return jsonResponse(req, { defects: store.listDefects(runId) });
          }

          if (method === "POST") {
            const body = await readJsonBody<CreateDefectInput>(req);
            if (!body) {
              return errorResponse(req, 400, "INVALID_JSON", "Request body must be valid JSON.");
            }
            if (typeof body.title !== "string" || !body.title.trim()) {
              return errorResponse(req, 400, "VALIDATION_ERROR", "Field 'title' is required.");
            }
            const defect = store.createDefect(runId, body);
            return jsonResponse(req, { defect }, 201);
          }
        }

        // POST /api/runs/:id/probe
        const probeMatch = pathname.match(/^\/api\/runs\/([^/]+)\/probe$/);
        if (probeMatch && method === "POST") {
          const runId = safeDecodeParam(probeMatch[1]!);
          if (!runId) return errorResponse(req, 400, "INVALID_ID", "Malformed run ID.");
          const run = store.getRun(runId);
          if (!run) return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);

          const body = await readJsonBody<{
            urls?: Partial<StackUrls>;
            timeoutMs?: number;
          }>(req);
          const urls = body?.urls
            ? mergeStackUrls({ ...run.urls, ...body.urls })
            : run.urls;
          const timeoutMs = typeof body?.timeoutMs === "number" ? body.timeoutMs : 2500;
          const report = await probeStack(urls, timeoutMs);
          return jsonResponse(req, { report });
        }

        // GET /api/runs/:id/actions
        const actionLogsMatch = pathname.match(/^\/api\/runs\/([^/]+)\/actions$/);
        if (actionLogsMatch && method === "GET") {
          const runId = safeDecodeParam(actionLogsMatch[1]!);
          if (!runId) return errorResponse(req, 400, "INVALID_ID", "Malformed run ID.");
          const run = store.getRun(runId);
          if (!run) return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);

          const limitRaw = Number(url.searchParams.get("limit") || 100);
          const limit = Number.isFinite(limitRaw) ? limitRaw : 100;
          return jsonResponse(req, { logs: store.listActionLogs(runId, limit) });
        }

        // POST /api/runs/:id/actions/:actionId
        const actionExecMatch = pathname.match(/^\/api\/runs\/([^/]+)\/actions\/([^/]+)$/);
        if (actionExecMatch && method === "POST") {
          const runId = safeDecodeParam(actionExecMatch[1]!);
          const actionId = safeDecodeParam(actionExecMatch[2]!);
          if (!runId || !actionId) {
            return errorResponse(req, 400, "INVALID_ID", "Malformed run ID or action ID.");
          }
          const run = store.getRun(runId);
          if (!run) return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);

          const body = await readJsonBody<{
            dryRun?: boolean;
            confirmPhrase?: string;
            params?: Record<string, string>;
          }>(req);
          if (!body) {
            return errorResponse(req, 400, "INVALID_JSON", "Request body must be valid JSON.");
          }

          const result = await executeDataAction(store, run, {
            actionId,
            dryRun: Boolean(body.dryRun),
            confirmPhrase: typeof body.confirmPhrase === "string" ? body.confirmPhrase : undefined,
            params: body.params && typeof body.params === "object" ? body.params : {},
            repoRoot,
          });

          if (result.statusCode >= 400) {
            return errorResponse(
              req,
              result.statusCode,
              result.errorCode ?? "ACTION_ERROR",
              result.summary,
              {
                outputText: result.outputText,
                action: result.action,
                log: result.log,
              },
            );
          }

          return jsonResponse(req, result, result.statusCode);
        }

        // GET /api/runs/:id/export/markdown?compareWith=
        const exportMdMatch = pathname.match(/^\/api\/runs\/([^/]+)\/export\/markdown$/);
        if (exportMdMatch && method === "GET") {
          const runId = safeDecodeParam(exportMdMatch[1]!);
          if (!runId) return errorResponse(req, 400, "INVALID_ID", "Malformed run ID.");
          const compareWith = url.searchParams.get("compareWith")?.trim() || undefined;
          const markdown = renderMarkdownSignOffReport(store, runId, compareWith);
          if (markdown === null) {
            return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);
          }
          const headers = buildCorsHeaders(req);
          headers.set("Content-Type", "text/markdown; charset=utf-8");
          headers.set(
            "Content-Disposition",
            `attachment; filename="uat-signoff-${safeFileSlug(runId)}.md"`,
          );
          return new Response(markdown, { status: 200, headers });
        }

        // GET /api/runs/:id/export/json
        const exportJsonMatch = pathname.match(/^\/api\/runs\/([^/]+)\/export\/json$/);
        if (exportJsonMatch && method === "GET") {
          const runId = safeDecodeParam(exportJsonMatch[1]!);
          if (!runId) return errorResponse(req, 400, "INVALID_ID", "Malformed run ID.");
          const snapshot = store.exportRunSnapshot(runId);
          if (!snapshot) {
            return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);
          }
          return jsonResponse(req, snapshot, 200, {
            "Content-Disposition": `attachment; filename="uat-run-${safeFileSlug(runId)}.json"`,
          });
        }

        // GET /api/runs/:id/export/defects.csv
        const exportCsvMatch = pathname.match(/^\/api\/runs\/([^/]+)\/export\/defects\.csv$/);
        if (exportCsvMatch && method === "GET") {
          const runId = safeDecodeParam(exportCsvMatch[1]!);
          if (!runId) return errorResponse(req, 400, "INVALID_ID", "Malformed run ID.");
          const csv = renderDefectsCsv(store, runId);
          if (csv === null) {
            return errorResponse(req, 404, "RUN_NOT_FOUND", `Run '${runId}' not found.`);
          }
          const headers = buildCorsHeaders(req);
          headers.set("Content-Type", "text/csv; charset=utf-8");
          headers.set(
            "Content-Disposition",
            `attachment; filename="uat-defects-${safeFileSlug(runId)}.csv"`,
          );
          return new Response(csv, { status: 200, headers });
        }

        return errorResponse(
          req,
          404,
          "NOT_FOUND",
          `No API route matches ${method} ${pathname}`,
        );
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        return errorResponse(req, 500, "INTERNAL_ERROR", message);
      }
    }

    // ── Static Frontend Serving + SPA Fallback ──────────────────────────────
    if (method === "GET" || method === "HEAD") {
      return serveStaticAsset(req, pathname, distDir);
    }

    return errorResponse(req, 405, "METHOD_NOT_ALLOWED", `Method ${method} not allowed.`);
  };

  const server = Bun.serve({
    port,
    hostname,
    fetch: handleRequest,
  });

  const url = `http://${server.hostname}:${server.port}`;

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

if (import.meta.main) {
  const instance = createUatServer();
  console.log(
    `[UAT Studio] Listening on ${instance.url} (DB: ${instance.store.dbPath})`,
  );

  const shutdown = () => {
    console.log("\n[UAT Studio] Shutting down...");
    instance.stop();
    process.exit(0);
  };

  process.on("SIGINT", shutdown);
  process.on("SIGTERM", shutdown);
}
