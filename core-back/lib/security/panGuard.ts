import type { NextFunction, Request, Response } from "express";
import { ApiError } from "../error";
import {
  containsPanText,
  isPanValue,
  panFieldName,
} from "./redact";

export { redactPanText as redactPan } from "./redact";

export const PAN_NOT_ACCEPTED = "PAN_NOT_ACCEPTED";

/** Path prefixes that may receive PAN data (none today: a PCI scope decision). */
export const PAN_ALLOWLIST_PREFIXES: readonly string[] = [];

/** Payer and merchant channels are scanned; admin/report routes are not. */
export const panGuardApplies = (path: string): boolean => {
  if (
    PAN_ALLOWLIST_PREFIXES.some(
      (prefix) => path === prefix || path.startsWith(`${prefix}/`),
    )
  ) {
    return false;
  }
  return (
    path.startsWith("/internal/checkout")
    || path.startsWith("/internal/merchant")
    || path.startsWith("/api/public")
  );
};

/** Raw merchant uploads are evidence/document bytes, never card forms. */
const RAW_UPLOAD_PATHS: ReadonlyArray<RegExp> = [
  /\/onboarding\/kyb-documents\/?$/,
  /\/disputes\/[^/]+\/attachments\/?$/,
  /\/disputes\/[^/]+\/evidence\/?$/,
  /\/reconciliation\/upload\/?$/,
  /\/assets\/upload\/?$/,
];

const isRawUpload = (path: string): boolean =>
  RAW_UPLOAD_PATHS.some((pattern) => pattern.test(path));

export interface PanViolation {
  path: string;
  reason: "FIELD_NAME" | "VALUE";
}

const scan = (value: unknown, path: string, depth: number): PanViolation | null => {
  if (depth > 32) {
    return { path, reason: "VALUE" };
  }
  if (typeof value === "string") {
    return isPanValue(value) || containsPanText(value)
      ? { path, reason: "VALUE" }
      : null;
  }
  if (typeof value === "number" || typeof value === "bigint") {
    return isPanValue(String(value)) ? { path, reason: "VALUE" } : null;
  }
  if (Array.isArray(value)) {
    for (let index = 0; index < value.length; index += 1) {
      const found = scan(value[index], `${path}[${index}]`, depth + 1);
      if (found) return found;
    }
    return null;
  }
  if (typeof value === "object" && value !== null) {
    for (const [key, entry] of Object.entries(value as Record<string, unknown>)) {
      const childPath = `${path}.${key}`;
      if (panFieldName(key)) {
        return { path: childPath, reason: "FIELD_NAME" };
      }
      const found = scan(entry, childPath, depth + 1);
      if (found) return found;
    }
  }
  return null;
};

/** Find the first PAN/CVV field or value. */
export const scanForPan = (value: unknown): PanViolation | null => scan(value, "$", 0);

const refusal = (details?: PanViolation): ApiError =>
  new ApiError(
    400,
    PAN_NOT_ACCEPTED,
    "Card data is not accepted by this endpoint",
    details ? { path: details.path, reason: details.reason } : undefined,
  );

/** Throw `400 PAN_NOT_ACCEPTED` for a JSON-like body (no-op outside payer/merchant paths). */
export const assertNoPan = (path: string, value: unknown): void => {
  if (!panGuardApplies(path)) {
    return;
  }
  const violation = scanForPan(value);
  if (violation) {
    throw refusal(violation);
  }
};

const scanTextBody = (path: string, body: Buffer | string): void => {
  const text = typeof body === "string" ? body : body.toString("utf8");
  if (text.length === 0) {
    return;
  }
  try {
    assertNoPan(path, JSON.parse(text) as unknown);
    return;
  } catch (error) {
    if (error instanceof ApiError) {
      throw error;
    }
    // Not JSON: an urlencoded form can still carry `card_number=…`.
    if (text.includes("=")) {
      const fields: Record<string, string> = {};
      for (const pair of new URLSearchParams(text)) {
        fields[pair[0]] = pair[1];
      }
      assertNoPan(path, fields);
      return;
    }
  }
  if (containsPanText(text)) {
    throw refusal();
  }
};

/**
 * Express middleware: mounted once in `createApp` after the body parsers, before the routers.
 *
 * Raw payer callbacks (`/internal/checkout/inbound`) are scanned as JSON/urlencoded/text; merchant
 * document uploads are skipped (their bytes are not a card form).
 */
export const panGuardMiddleware = (
  request: Request,
  _response: Response,
  next: NextFunction,
): void => {
  try {
    if (!panGuardApplies(request.path)) {
      next();
      return;
    }
    if (Buffer.isBuffer(request.body) || typeof request.body === "string") {
      if (isRawUpload(request.path)) {
        next();
        return;
      }
      scanTextBody(request.path, request.body);
      next();
      return;
    }
    assertNoPan(request.path, request.body);
    next();
  } catch (error) {
    next(error);
  }
};
