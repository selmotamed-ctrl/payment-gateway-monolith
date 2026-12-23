import { HttpError, json, readJsonBody } from "../http.ts";
import type { StoredSession, UatStore } from "../store.ts";
import { createReadOnlyClients } from "../product-client.ts";
import { VERIFIER_SPECS } from "../../catalog/l5/verifiers.ts";
import { VERIFIER_IDS, PARAMS_BY_CHECK, runVerifier } from "../verifiers/registry.ts";
import { getLastPreparedLinkKey } from "../datalab/actions.ts";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseVerifyBody(checkId: string, body: unknown): Record<string, string> {
  if (!isRecord(body)) {
    throw new HttpError(400, "INVALID_PARAMS", "Invalid parameter: body.");
  }
  for (const key of Object.keys(body)) {
    if (key !== "params") {
      throw new HttpError(400, "INVALID_PARAMS", `Invalid parameter: ${key}.`);
    }
  }
  if (body.params === undefined) return {};
  const rawParams = body.params;
  if (!isRecord(rawParams)) {
    throw new HttpError(400, "INVALID_PARAMS", "Invalid parameter: params.");
  }
  const allowed = new Set(PARAMS_BY_CHECK[checkId]?.allowed ?? []);
  const params: Record<string, string> = {};
  for (const key of Object.keys(rawParams)) {
    if (!allowed.has(key)) {
      throw new HttpError(400, "INVALID_PARAMS", `Invalid parameter: ${key}.`);
    }
    const value = rawParams[key];
    if (typeof value !== "string" || value.length > 256) {
      throw new HttpError(400, "INVALID_PARAMS", `Invalid parameter: ${key}.`);
    }
    params[key] = value;
  }
  return params;
}

export async function handleVerifyRequest(
  req: Request,
  method: string,
  pathname: string,
  session: StoredSession,
  store: UatStore,
): Promise<Response | null> {
  if (pathname === "/api/verify/catalog") {
    if (method !== "GET") return null;
    return json(req, {
      checks: VERIFIER_IDS.map((checkId) => ({
        checkId,
        expected: [...(VERIFIER_SPECS[checkId]?.expected ?? [])],
      })),
    });
  }

  const match = /^\/api\/verify\/([^/]+)$/.exec(pathname);
  if (!match) return null;
  if (method !== "POST") return null;
  const rawId = match[1] ?? "";
  let checkId: string;
  try {
    checkId = decodeURIComponent(rawId);
  } catch {
    throw new HttpError(400, "INVALID_PARAMS", "Invalid parameter: checkId.");
  }
  if (!VERIFIER_SPECS[checkId]) {
    throw new HttpError(404, "VERIFIER_NOT_FOUND", "Unknown verifier check.");
  }
  const body = await readJsonBody(req, 8192);
  const params = parseVerifyBody(checkId, body);
  const clients = createReadOnlyClients({ readOnly: true });
  const ctx = {
    clients,
    lastPreparedLinkKey: getLastPreparedLinkKey(session.id),
    now: new Date(),
  };
  const result = await runVerifier(checkId, params, ctx);
  store.recordVerification({
    sessionId: session.id,
    checkId,
    status: result.status,
    observed: result.observed,
    checkedAt: result.checkedAt,
  });
  return json(req, result);
}
