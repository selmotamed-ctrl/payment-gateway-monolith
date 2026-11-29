/**
 * Fake-Rails journey matrix for the dual-core replay.
 *
 * The matrix drives the same payer journey through the TypeScript core and the Rust core, then
 * compares:
 * - every HTTP step (status, allow-listed headers, normalised body);
 * - the terminal attempt state recorded in each database;
 * - the journal control totals for the attempt and its refund adjustment;
 * - the outbox events and audit rows created by the journey;
 * - the Fake Rails transaction status/amount (never its OTP).
 *
 * Journeys are Sandbox-plane only. That is the plane where Fake Rails is mandatory and where both
 * implementations expose the refund endpoint. The harness sets an explicit Fake Rails scenario
 * before each journey, so a fate is deterministic and not inherited from a previous run.
 */

import type { CoreChannelName } from "./core-pki";
import type { FakeRailsHandle, FakeRailsTransaction } from "./fake-rails-launcher";
import { declineScenario } from "./fake-rails-launcher";
import {
  diffResponses,
  formatDifferences,
  normalizeResponse,
  type DiffEntry,
  type NormalizeOptions,
} from "./normalize";
import {
  compareSnapshots,
  type JourneyDbSnapshot,
} from "./db-snapshot";

export type JourneyScenario = "healthy" | "timeout_on_confirm" | "decline";

export interface JourneyDefinition {
  id: string;
  description: string;
  railCode: string;
  scenario: JourneyScenario;
  /** Confirm with a deliberately wrong OTP. */
  wrongOtp?: boolean;
  /** Refund the successful attempt through the Sandbox endpoint. */
  refund?: boolean;
  /** Statuses the attempt must end in; `null` means "anything except SUCCEEDED". */
  expectedAttemptStatus: string[] | null;
  notExpectedAttemptStatus?: string[];
}

export const JOURNEY_MATRIX: readonly JourneyDefinition[] = [
  {
    id: "edfali-success",
    description: "Edfali OTP success",
    railCode: "edfali",
    scenario: "healthy",
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "edfali-wrong-otp",
    description: "Edfali wrong OTP is retryable and never succeeds",
    railCode: "edfali",
    scenario: "healthy",
    wrongOtp: true,
    expectedAttemptStatus: null,
    notExpectedAttemptStatus: ["SUCCEEDED", "PARTIALLY_REFUNDED", "REFUNDED"],
  },
  {
    id: "sadad-success",
    description: "Sadad OTP success",
    railCode: "sadad",
    scenario: "healthy",
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "edfali-decline",
    description: "Edfali terminal decline at SUBMIT",
    railCode: "edfali",
    scenario: "decline",
    expectedAttemptStatus: ["FAILED"],
  },
  {
    id: "edfali-timeout",
    description: "Edfali timeout above the step TTL",
    railCode: "edfali",
    scenario: "timeout_on_confirm",
    expectedAttemptStatus: ["UNKNOWN", "FAILED", "AWAITING_CUSTOMER"],
  },
  {
    id: "edfali-refund",
    description: "Edfali success followed by a full Sandbox refund",
    railCode: "edfali",
    scenario: "healthy",
    refund: true,
    expectedAttemptStatus: ["SUCCEEDED", "PARTIALLY_REFUNDED", "REFUNDED"],
  },
] as const;

export const journeyById = (id: string): JourneyDefinition => {
  const found = JOURNEY_MATRIX.find((entry) => entry.id === id);
  if (!found) {
    throw new Error(
      `PARITY_JOURNEY_UNKNOWN: ${id} (known: ${JOURNEY_MATRIX.map((entry) => entry.id).join(", ")})`,
    );
  }
  return found;
};

export interface JourneyHttpStep {
  name: string;
  method: string;
  path: string;
  status: number;
  headers: Record<string, string | string[]>;
  bodyText: string;
  body: unknown;
  normalize?: NormalizeOptions;
}

export interface JourneySide {
  label: "ts" | "rs";
  linkKey: string;
  merchantId: string;
  adminToken: string;
  merchantToken: string;
  request: (input: {
    method: string;
    path: string;
    headers?: Record<string, string>;
    body?: unknown;
    channel: CoreChannelName;
    timeoutMs?: number;
  }) => Promise<{ status: number; headers: Record<string, string | string[]>; bodyText: string }>;
}

export interface JourneyObservation {
  journey: string;
  side: "ts" | "rs";
  railCode: string;
  attemptId: string | null;
  adjustmentId: string | null;
  attemptStatus: string | null;
  steps: JourneyHttpStep[];
  fakeRails: {
    status: string | null;
    amountLyd: string | null;
    railCode: string | null;
  };
  db?: JourneyDbSnapshot;
  error?: string;
}

export interface JourneySideResult {
  observation: JourneyObservation;
  error?: string;
}

const jsonBody = (text: string): unknown => {
  if (text.trim().length === 0) return null;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return text;
  }
};

const asRecord = (value: unknown): Record<string, unknown> =>
  value !== null && typeof value === "object" ? (value as Record<string, unknown>) : {};

const stringValue = (value: unknown): string | null =>
  typeof value === "string" && value.length > 0 ? value : null;

interface VisibleRail {
  code: string;
  fields: Array<Record<string, unknown>>;
}

const parseLinkView = (body: unknown): { rails: VisibleRail[] } => {
  const record = asRecord(body);
  const raw = Array.isArray(record.visibleRails) ? record.visibleRails : [];
  return {
    rails: raw.map((entry) => {
      const rail = asRecord(entry);
      return {
        code: String(rail.code ?? ""),
        fields: Array.isArray(rail.fields)
          ? rail.fields.map((field) => asRecord(field))
          : [],
      };
    }),
  };
};

const matches = (value: string, field: Record<string, unknown>): boolean => {
  const regex = stringValue(field.regex);
  if (regex) {
    try {
      if (!new RegExp(regex).test(value)) return false;
    } catch {
      return false;
    }
  }
  const min = typeof field.minLength === "number" ? field.minLength : undefined;
  const max = typeof field.maxLength === "number" ? field.maxLength : undefined;
  if (min !== undefined && value.length < min) return false;
  if (max !== undefined && value.length > max) return false;
  return true;
};

const candidatesFor = (field: Record<string, unknown>): string[] => {
  const inputType = String(field.inputType ?? "").toLowerCase();
  const key = String(field.key ?? "").toLowerCase();
  const options = Array.isArray(field.options) ? field.options.map(String) : [];
  if (options.length > 0) return options;
  if (inputType === "phone" || key.includes("mobile") || key.includes("phone")) {
    return ["0912345678", "0910000001", "0900000000"];
  }
  if (inputType === "otp" || key === "otp") {
    const length =
      typeof field.minLength === "number"
        ? field.minLength
        : typeof field.maxLength === "number"
          ? field.maxLength
          : 4;
    return ["0".repeat(Math.max(4, Math.min(8, length))), "1234", "123456"];
  }
  if (key.includes("birth")) return ["1990", "1985", "2000"];
  if (inputType === "numeric") return ["1", "100", "1000000"];
  return ["PARITYTEST", "TEST", "1"];
};

/** Fill a rail's declared form fields from its own descriptors (no rail-specific table). */
export const buildJourneyFormData = (rail: VisibleRail): Record<string, string> => {
  const form: Record<string, string> = {};
  for (const field of rail.fields) {
    const key = stringValue(field.key);
    if (!key) continue;
    const candidate = candidatesFor(field).find((value) => matches(value, field));
    if (candidate === undefined) {
      throw new Error(
        `PARITY_RAIL_FIELD_UNSUPPORTED: ${rail.code}.${key} has no sample that satisfies its rule`,
      );
    }
    form[key] = candidate;
  }
  return form;
};

const chooseRail = (view: { rails: VisibleRail[] }, railCode: string): VisibleRail => {
  const rail = view.rails.find((entry) => entry.code === railCode);
  if (!rail) {
    throw new Error(
      `PARITY_RAIL_MISSING: ${railCode} is not visible on the link (visible: ${view.rails
        .map((entry) => entry.code)
        .join(", ") || "none"})`,
    );
  }
  return rail;
};

const wrongOtpFor = (otp: string): string => {
  const last = otp.slice(-1);
  const replacement = last === "0" ? "1" : "0";
  return `${otp.slice(0, -1)}${replacement}`;
};

const journeyNormalize: NormalizeOptions = {
  dropKeys: [
    "attemptId",
    "adjustmentId",
    "journalEntryId",
    "reference",
    "providerReference",
    "networkReference",
    "clientSecret",
    "testToken",
    "testTokenWarning",
    "apiToken",
  ],
  dropPaths: ["clientAction/attemptReference"],
  placeholders: [
    {
      name: "sandbox-link-key",
      pattern: "^sbx_[A-Za-z0-9_-]+$",
      placeholder: "<sbx-link-key>",
    },
  ],
};

const normalizeStep = (step: JourneyHttpStep) =>
  normalizeResponse(
    { status: step.status, headers: step.headers, body: step.bodyText },
    { ...journeyNormalize, ...(step.normalize ?? {}) },
  );

export interface ExecuteJourneyInput {
  journey: JourneyDefinition;
  side: JourneySide;
  fakeRails: FakeRailsHandle;
  /** Optional database snapshot; omitted by the pure unit tests. */
  snapshot?: (attemptId: string) => Promise<JourneyDbSnapshot>;
}

/**
 * Run one journey on one side. The Fake Rails scenario must already be set by the caller (the
 * matrix switches it before running both sides); this function only talks to the core and reads
 * the resulting transaction.
 */
export const executeJourney = async (
  input: ExecuteJourneyInput,
): Promise<JourneySideResult> => {
  const { journey, side, fakeRails } = input;
  const steps: JourneyHttpStep[] = [];
  const push = async (step: {
    name: string;
    method: string;
    path: string;
    body?: unknown;
    channel: CoreChannelName;
    headers?: Record<string, string>;
    timeoutMs?: number;
  }): Promise<JourneyHttpStep> => {
    const headers: Record<string, string> = {
      accept: "application/json",
      "x-edge-service": step.channel === "checkout" ? "checkout-back" : "merchant-back",
      "x-client-user-agent": "parity-dual-db",
      ...(step.channel === "merchant"
        ? { authorization: `Bearer ${side.merchantToken}` }
        : {}),
      ...(step.headers ?? {}),
    };
    const bodyText = step.body === undefined ? undefined : JSON.stringify(step.body);
    if (bodyText !== undefined) headers["content-type"] = "application/json";
    const response = await side.request({
      method: step.method,
      path: step.path,
      headers,
      ...(step.body !== undefined ? { body: step.body } : {}),
      channel: step.channel,
      ...(step.timeoutMs !== undefined ? { timeoutMs: step.timeoutMs } : {}),
    });
    const record: JourneyHttpStep = {
      name: step.name,
      method: step.method,
      path: step.path,
      status: response.status,
      headers: response.headers,
      bodyText: response.bodyText,
      body: jsonBody(response.bodyText),
    };
    steps.push(record);
    return record;
  };

  const observation: JourneyObservation = {
    journey: journey.id,
    side: side.label,
    railCode: journey.railCode,
    attemptId: null,
    adjustmentId: null,
    attemptStatus: null,
    steps,
    fakeRails: { status: null, amountLyd: null, railCode: null },
  };

  try {
    const viewStep = await push({
      name: "link view",
      method: "GET",
      path: `/internal/checkout/pay/${side.linkKey}`,
      channel: "checkout",
    });
    if (viewStep.status !== 200) {
      throw new Error(`PARITY_LINK_VIEW_FAILED: status ${viewStep.status}`);
    }
    const rail = chooseRail(parseLinkView(viewStep.body), journey.railCode);
    const formData = buildJourneyFormData(rail);
    const idempotencyKey = `parity_${journey.id.replace(/[^a-z0-9]+/gi, "_")}_${side.label}_${Date.now().toString(36)}`;

    const initiateStep = await push({
      name: "initiate",
      method: "POST",
      path: `/internal/checkout/pay/${side.linkKey}/initiate`,
      channel: "checkout",
      body: { railCode: journey.railCode, formData, idempotencyKey },
    });
    const initiate = asRecord(initiateStep.body);
    const attemptId = stringValue(initiate.attemptId);
    const reference = stringValue(initiate.reference);
    if (initiateStep.status !== 201 || !attemptId || !reference) {
      throw new Error(
        `PARITY_INITIATE_FAILED: status ${initiateStep.status}, attemptId=${attemptId ?? "missing"}`,
      );
    }
    observation.attemptId = attemptId;

    const fakeTransaction: FakeRailsTransaction | null = await fakeRails.findTransaction({
      reference,
      railCode: journey.railCode,
    });
    if (fakeTransaction) {
      observation.fakeRails = {
        status: fakeTransaction.status,
        amountLyd: fakeTransaction.amountLyd,
        railCode: fakeTransaction.railCode,
      };
    }

    if (journey.wrongOtp) {
      const otp = fakeTransaction?.expectedOtp
        ? wrongOtpFor(fakeTransaction.expectedOtp)
        : "0000";
      await push({
        name: "confirm wrong OTP",
        method: "POST",
        path: `/internal/checkout/pay/${side.linkKey}/logs/${attemptId}/confirm`,
        channel: "checkout",
        timeoutMs: 20_000,
        body: { otp, idempotencyKey: `${idempotencyKey}_confirm` },
      });
    } else {
      const otp = fakeTransaction?.expectedOtp;
      if (!otp) {
        throw new Error(
          `PARITY_OTP_NOT_FOUND: Fake Rails has no transaction for ${journey.railCode} reference ${reference}`,
        );
      }
      await push({
        name: "confirm",
        method: "POST",
        path: `/internal/checkout/pay/${side.linkKey}/logs/${attemptId}/confirm`,
        channel: "checkout",
        timeoutMs: 25_000,
        body: { otp, idempotencyKey: `${idempotencyKey}_confirm` },
      });
    }

    const logStep = await push({
      name: "attempt log",
      method: "GET",
      path: `/internal/checkout/pay/${side.linkKey}/logs/${attemptId}`,
      channel: "checkout",
    });
    observation.attemptStatus =
      stringValue(asRecord(logStep.body).status) ?? stringValue(asRecord(logStep.body).attemptStatus);

    if (journey.refund) {
      const refundStep = await push({
        name: "refund",
        method: "POST",
        path: `/internal/sandbox/merchant/payments/${attemptId}/refund`,
        channel: "merchant",
        body: { reason: "parity dual-db journey refund" },
      });
      observation.adjustmentId = stringValue(asRecord(refundStep.body).adjustmentId);
    }

    if (input.snapshot && observation.attemptId) {
      observation.db = await input.snapshot(observation.attemptId);
      if (observation.db.attempt) observation.attemptStatus = observation.db.attempt.status;
    }

    const status = observation.attemptStatus;
    if (journey.expectedAttemptStatus && (!status || !journey.expectedAttemptStatus.includes(status))) {
      observation.error =
        `PARITY_JOURNEY_STATUS: ${journey.id} on ${side.label} ended ${status ?? "<missing>"}, ` +
        `expected ${journey.expectedAttemptStatus.join("|")}`;
    } else if (
      journey.notExpectedAttemptStatus &&
      status &&
      journey.notExpectedAttemptStatus.includes(status)
    ) {
      observation.error =
        `PARITY_JOURNEY_STATUS: ${journey.id} on ${side.label} must not end ${status}`;
    }
    return { observation, ...(observation.error ? { error: observation.error } : {}) };
  } catch (error) {
    observation.error = (error as Error).message;
    return { observation, error: observation.error };
  }
};

export interface JourneyComparison {
  journey: string;
  passed: boolean;
  sideA: JourneyObservation;
  sideB: JourneyObservation;
  steps: Array<{
    name: string;
    aStatus: number;
    bStatus: number;
    differences: DiffEntry[];
    passed: boolean;
  }>;
  dbDifferences: DiffEntry[];
  differences: DiffEntry[];
  notes: string[];
}

const stepComparison = (
  a: JourneyHttpStep,
  b: JourneyHttpStep,
): { differences: DiffEntry[]; passed: boolean } => {
  const differences = diffResponses(normalizeStep(a), normalizeStep(b)).differences;
  return { differences, passed: differences.length === 0 };
};

/** Compare the two sides of one journey, including the database snapshot when present. */
export const compareJourneyObservations = (
  journey: JourneyDefinition,
  a: JourneyObservation,
  b: JourneyObservation,
): JourneyComparison => {
  const notes: string[] = [];
  const steps: JourneyComparison["steps"] = [];
  const length = Math.max(a.steps.length, b.steps.length);
  for (let index = 0; index < length; index += 1) {
    const left = a.steps[index];
    const right = b.steps[index];
    if (!left || !right) {
      steps.push({
        name: left?.name ?? right?.name ?? `step ${index + 1}`,
        aStatus: left?.status ?? 0,
        bStatus: right?.status ?? 0,
        differences: [
          {
            path: "/step",
            kind: left ? "missing-right" : "missing-left",
            left: left ? "executed" : "missing",
            right: right ? "executed" : "missing",
          },
        ],
        passed: false,
      });
      continue;
    }
    const comparison = stepComparison(left, right);
    steps.push({
      name: left.name,
      aStatus: left.status,
      bStatus: right.status,
      ...comparison,
    });
  }

  let dbDifferences: DiffEntry[] = [];
  if (a.db && b.db) {
    dbDifferences = compareSnapshots(a.db, b.db).differences;
  } else if (a.db || b.db) {
    dbDifferences = [
      {
        path: "/db",
        kind: a.db ? "missing-right" : "missing-left",
        left: a.db ? "snapshot" : "missing",
        right: b.db ? "snapshot" : "missing",
      },
    ];
  }

  if (a.attemptStatus !== b.attemptStatus) {
    dbDifferences.push({
      path: "/attemptStatus",
      kind: "value",
      left: a.attemptStatus,
      right: b.attemptStatus,
    });
  }
  if (a.fakeRails.status !== b.fakeRails.status) {
    dbDifferences.push({
      path: "/fakeRails/status",
      kind: "value",
      left: a.fakeRails.status,
      right: b.fakeRails.status,
    });
  }
  if (a.fakeRails.amountLyd !== b.fakeRails.amountLyd) {
    dbDifferences.push({
      path: "/fakeRails/amountLyd",
      kind: "value",
      left: a.fakeRails.amountLyd,
      right: b.fakeRails.amountLyd,
    });
  }
  if (a.error) notes.push(`ts: ${a.error}`);
  if (b.error) notes.push(`rs: ${b.error}`);
  if (a.error || b.error) {
    dbDifferences.push({
      path: "/journeyError",
      kind: "value",
      left: a.error ?? null,
      right: b.error ?? null,
    });
  }

  const differences = [
    ...steps.flatMap((step) => step.differences),
    ...dbDifferences,
  ];
  return {
    journey: journey.id,
    passed: differences.length === 0,
    sideA: a,
    sideB: b,
    steps,
    dbDifferences,
    differences,
    notes,
  };
};

/** Human-readable lines for the console and the Markdown report. */
export const journeyDiffLines = (comparison: JourneyComparison, limit = 12): string[] => {
  const lines = formatDifferences(comparison.differences, limit);
  for (const note of comparison.notes) lines.push(`note: ${note}`);
  return lines;
};

/** Apply the Fake Rails scenario for a journey (called before each side runs). */
export const applyJourneyScenario = async (
  fakeRails: FakeRailsHandle,
  journey: JourneyDefinition,
): Promise<void> => {
  if (journey.scenario === "healthy") {
    await fakeRails.setPreset(journey.railCode, "healthy");
    return;
  }
  if (journey.scenario === "timeout_on_confirm") {
    await fakeRails.setPreset(journey.railCode, "timeout_on_confirm");
    return;
  }
  await fakeRails.putScenario(journey.railCode, declineScenario());
};

/** Reset all rail scenarios after a journey so the next one starts from a known state. */
export const resetJourneyScenarios = async (fakeRails: FakeRailsHandle): Promise<void> => {
  await fakeRails.resetScenarios();
};
