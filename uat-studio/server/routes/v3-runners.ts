import { HttpError, json, readJsonBody } from "../http.ts";
import type { StoredSession, UatStore } from "../store.ts";
import { getVerificationRunner } from "../../catalog/runners.ts";
import { listRunners, preflightRunner, runRunner } from "../runners/v3-runners.ts";

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseRunnerRoute(
  pathname: string,
): { runnerId: string; operation: "preflight" | "run" } | null {
  const match = /^\/api\/v3\/runners\/([^/]+)\/(preflight|run)$/.exec(pathname);
  if (!match) return null;
  let runnerId: string;
  try {
    runnerId = decodeURIComponent(match[1] ?? "");
  } catch {
    return null;
  }
  return {
    runnerId,
    operation: match[2] as "preflight" | "run",
  };
}

export async function handleV3RunnersRequest(
  req: Request,
  method: string,
  pathname: string,
  url: URL,
  session: StoredSession,
  store: UatStore,
): Promise<Response | null> {
  if (pathname === "/api/v3/runners") {
    if (method !== "GET") return null;
    return json(req, { runners: listRunners(), version: "3.2.0" });
  }

  if (pathname.startsWith("/api/v3/runners/") && method === "GET") {
    const rawId = pathname.slice("/api/v3/runners/".length);
    if (rawId.length > 0 && !rawId.includes("/")) {
      let runnerId: string;
      try {
        runnerId = decodeURIComponent(rawId);
      } catch {
        throw new HttpError(400, "INVALID_REQUEST", "Invalid runner id.");
      }
      const runner = getVerificationRunner(runnerId);
      if (!runner) throw new HttpError(404, "RUNNER_NOT_FOUND", "Unknown Verification Runner action.");
      return json(req, { runner, version: "3.2.0" });
    }
    return null;
  }

  if (pathname === "/api/v3/runners/logs") {
    if (method !== "GET") return null;
    const rawLimit = url.searchParams.get("limit");
    const parsedLimit =
      rawLimit === null || rawLimit.trim().length === 0 ? 50 : Number(rawLimit);
    const logs = store.listV3RunnerLogs(
      session.id,
      Number.isFinite(parsedLimit) ? parsedLimit : 50,
    );
    return json(req, { logs });
  }

  const route = parseRunnerRoute(pathname);
  if (!route) return null;
  if (method !== "POST") return null;
  const runner = getVerificationRunner(route.runnerId);
  if (!runner) throw new HttpError(404, "RUNNER_NOT_FOUND", "Unknown Verification Runner action.");

  if (route.operation === "preflight") {
    const body = await readJsonBody(req, 2048);
    if (!isPlainObject(body) || Object.keys(body).length > 0) {
      throw new HttpError(400, "INVALID_REQUEST", "Request body must be an empty JSON object.");
    }
    const result = await preflightRunner(runner.id, session.id);
    return json(req, result);
  }

  const body = await readJsonBody(req, 4096);
  if (!isPlainObject(body)) {
    throw new HttpError(400, "INVALID_REQUEST", "Request body must be a JSON object.");
  }
  for (const key of Object.keys(body)) {
    if (key !== "confirmPhrase") {
      throw new HttpError(400, "INVALID_REQUEST", "Unknown body field.");
    }
  }
  if (body.confirmPhrase !== undefined && typeof body.confirmPhrase !== "string") {
    throw new HttpError(400, "INVALID_REQUEST", "confirmPhrase must be a string.");
  }
  const result = await runRunner(runner.id, body.confirmPhrase, session.id, store);
  return json(req, result);
}
