import { HttpError, json, readJsonBody } from "../http.ts";
import type { StoredSession, UatStore } from "../store.ts";
import { getDataLabActionV3 } from "../../catalog/datalab.ts";
import {
  listDataLabActionsV3,
  preflightActionV3,
  previewActionV3,
  runActionV3,
} from "../datalab/v3-actions.ts";

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseV3Route(
  pathname: string,
): { actionId: string; operation: "preflight" | "preview" | "run" } | null {
  const match = /^\/api\/v3\/datalab\/actions\/([^/]+)\/(preflight|preview|run)$/.exec(pathname);
  if (!match) return null;
  let actionId: string;
  try {
    actionId = decodeURIComponent(match[1] ?? "");
  } catch {
    return null;
  }
  return {
    actionId,
    operation: match[2] as "preflight" | "preview" | "run",
  };
}

function parseParamsOnlyBody(body: unknown): unknown {
  if (!isPlainObject(body)) {
    throw new HttpError(400, "INVALID_REQUEST", "Request body must be a JSON object.");
  }
  for (const key of Object.keys(body)) {
    if (key !== "params") {
      throw new HttpError(400, "INVALID_REQUEST", "Unknown body field.");
    }
  }
  if (body.params !== undefined && !isPlainObject(body.params)) {
    throw new HttpError(400, "INVALID_REQUEST", "params must be a JSON object.");
  }
  return body.params;
}

export async function handleV3DatalabRequest(
  req: Request,
  method: string,
  pathname: string,
  url: URL,
  session: StoredSession,
  store: UatStore,
): Promise<Response | null> {
  if (pathname === "/api/v3/datalab/actions") {
    if (method !== "GET") return null;
    return json(req, {
      actions: listDataLabActionsV3(),
      version: "3.2.0",
    });
  }

  if (pathname.startsWith("/api/v3/datalab/actions/") && method === "GET") {
    const rawId = pathname.slice("/api/v3/datalab/actions/".length);
    if (rawId.length > 0 && !rawId.includes("/")) {
      let actionId: string;
      try {
        actionId = decodeURIComponent(rawId);
      } catch {
        throw new HttpError(400, "INVALID_REQUEST", "Invalid action id.");
      }
      const action = getDataLabActionV3(actionId);
      if (!action) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");
      return json(req, { action, version: "3.2.0" });
    }
    return null;
  }

  if (pathname === "/api/v3/datalab/logs") {
    if (method !== "GET") return null;
    const rawLimit = url.searchParams.get("limit");
    const parsedLimit =
      rawLimit === null || rawLimit.trim().length === 0 ? 50 : Number(rawLimit);
    const logs = store.listV3Actions(
      session.id,
      Number.isFinite(parsedLimit) ? parsedLimit : 50,
    );
    return json(req, { logs });
  }

  const route = parseV3Route(pathname);
  if (!route) return null;
  if (method !== "POST") return null;

  const action = getDataLabActionV3(route.actionId);
  if (!action) throw new HttpError(404, "ACTION_NOT_FOUND", "Unknown Data Lab action.");

  if (route.operation === "preflight") {
    const body = await readJsonBody(req, 8192);
    const params = parseParamsOnlyBody(body);
    const result = await preflightActionV3(action.id, params, session.id);
    return json(req, result);
  }

  if (route.operation === "preview") {
    const body = await readJsonBody(req, 8192);
    const params = parseParamsOnlyBody(body);
    const result = await previewActionV3(action.id, params, session.id, store);
    return json(req, result);
  }

  const body = await readJsonBody(req, 16384);
  if (!isPlainObject(body)) {
    throw new HttpError(400, "INVALID_REQUEST", "Request body must be a JSON object.");
  }
  for (const key of Object.keys(body)) {
    if (key !== "params" && key !== "confirmPhrase") {
      throw new HttpError(400, "INVALID_REQUEST", "Unknown body field.");
    }
  }
  if (body.params !== undefined && !isPlainObject(body.params)) {
    throw new HttpError(400, "INVALID_REQUEST", "params must be a JSON object.");
  }
  if (body.confirmPhrase !== undefined && typeof body.confirmPhrase !== "string") {
    throw new HttpError(400, "INVALID_REQUEST", "confirmPhrase must be a string.");
  }
  const result = await runActionV3(
    action.id,
    body.confirmPhrase,
    body.params,
    session.id,
    store,
  );
  return json(req, result);
}
