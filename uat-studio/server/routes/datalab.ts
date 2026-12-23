import { HttpError, json, readJsonBody } from "../http.ts";
import type { StoredSession, UatStore } from "../store.ts";
import { bindDatalabStore, runAction } from "../datalab/actions.ts";
import { DATA_LAB_ACTIONS, getAction } from "../datalab/catalog.ts";
import { preflightAction } from "../datalab/preflight.ts";

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseActionRoute(
  pathname: string,
): { actionId: string; operation: "preflight" | "run" } | null {
  const match = /^\/api\/datalab\/actions\/([^/]+)\/(preflight|run)$/.exec(pathname);
  if (!match) return null;
  const rawId = match[1] ?? "";
  let actionId: string;
  try {
    actionId = decodeURIComponent(rawId);
  } catch {
    return null;
  }
  return {
    actionId,
    operation: match[2] === "preflight" ? "preflight" : "run",
  };
}

export async function handleDatalabRequest(
  req: Request,
  method: string,
  pathname: string,
  url: URL,
  session: StoredSession,
  store: UatStore,
): Promise<Response | null> {
  if (pathname === "/api/datalab/actions") {
    if (method !== "GET") return null;
    return json(req, {
      actions: DATA_LAB_ACTIONS.map((action) => ({
        id: action.id,
        title: action.title,
        plane: action.plane,
        mutates: action.mutates,
        risk: action.risk,
        confirmPhrase: action.confirmPhrase,
        description: action.description,
        replaces: [...action.replaces],
      })),
    });
  }

  if (pathname === "/api/datalab/logs") {
    if (method !== "GET") return null;
    const rawLimit = url.searchParams.get("limit");
    const parsedLimit =
      rawLimit === null || rawLimit.trim().length === 0 ? 25 : Number(rawLimit);
    const logs = store.listActionLogs(Number.isFinite(parsedLimit) ? parsedLimit : 25);
    return json(req, { logs });
  }

  const route = parseActionRoute(pathname);
  if (!route) return null;
  if (method !== "POST") return null;

  const action = getAction(route.actionId);
  if (!action) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
  bindDatalabStore(session.id, store);

  if (route.operation === "preflight") {
    const body = await readJsonBody(req, 1024);
    if (!isPlainObject(body) || Object.keys(body).length > 0) {
      throw new HttpError(
        400,
        "INVALID_REQUEST",
        "Request body must be an empty JSON object.",
      );
    }
    const result = await preflightAction(action.id, session.id);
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
  const confirmPhrase = body.confirmPhrase;
  if (confirmPhrase !== undefined && typeof confirmPhrase !== "string") {
    throw new HttpError(400, "INVALID_REQUEST", "confirmPhrase must be a string.");
  }
  const result = await runAction(action.id, confirmPhrase, session.id, store);
  return json(req, result);
}
