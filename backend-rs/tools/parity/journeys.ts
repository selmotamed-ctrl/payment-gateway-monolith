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

/**
 * The Fake Rails wire shape a journey exercises. It decides how the payer "completes" the
 * payment:
 *
 * - `otp`: the payer submits the OTP to `/confirm` (the current OTP_PULL rails);
 * - `embedded`, `redirect`, `qr`, `push`: the payer approves in the emulated app/page; the
 *   harness calls the emulator's checkout helper and lets the webhook/inquiry settle the attempt.
 */
export type JourneyShape = "otp" | "embedded" | "redirect" | "qr" | "push";

export interface JourneyDefinition {
  id: string;
  description: string;
  /** Core rail code (`rails.code`). */
  railCode: string;
  /** Fake Rails canonical rail code when it differs (`ly_pay`, `evopay`, ...). */
  fakeRailsRailCode?: string;
  /** Expected `collectionMode` on the link, when the rail declares one. */
  collectionMode?: string;
  shape: JourneyShape;
  /** Forwarded to `/initiate` for a rail whose flow is selected by sub-mode. */
  subMode?: string;
  scenario: JourneyScenario;
  /** Confirm with a deliberately wrong OTP. */
  wrongOtp?: boolean;
  /** Approve through the emulator's checkout helper before the webhook/inquiry is awaited. */
  simulateApproval?: boolean;
  /** Refund the successful attempt through the Sandbox endpoint. */
  refund?: boolean;
  /** Open a Sandbox dispute (chargeback intake) after a successful attempt. */
  dispute?: boolean;
  /** Statuses the attempt must end in; `null` means "anything except SUCCEEDED". */
  expectedAttemptStatus: string[] | null;
  notExpectedAttemptStatus?: string[];
  /** The journey is documented but not run; the reason appears in the matrix. */
  skipReason?: string;
  /** Maximum wait for an asynchronous settle (default 25 000 ms). */
  settleTimeoutMs?: number;
}

export const JOURNEY_MATRIX: readonly JourneyDefinition[] = [
  {
    id: "edfali-success",
    description: "Edfali OTP success",
    railCode: "edfali",
    collectionMode: "OTP_PULL",
    shape: "otp",
    scenario: "healthy",
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "edfali-wrong-otp",
    description: "Edfali wrong OTP is retryable and never succeeds",
    railCode: "edfali",
    collectionMode: "OTP_PULL",
    shape: "otp",
    scenario: "healthy",
    wrongOtp: true,
    expectedAttemptStatus: null,
    notExpectedAttemptStatus: ["SUCCEEDED", "PARTIALLY_REFUNDED", "REFUNDED"],
  },
  {
    id: "sadad-success",
    description: "Sadad OTP success",
    railCode: "sadad",
    collectionMode: "OTP_PULL",
    shape: "otp",
    scenario: "healthy",
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "edfali-decline",
    description: "Edfali terminal decline at SUBMIT",
    railCode: "edfali",
    collectionMode: "OTP_PULL",
    shape: "otp",
    scenario: "decline",
    expectedAttemptStatus: ["FAILED"],
  },
  {
    id: "edfali-timeout",
    description: "Edfali timeout above the step TTL",
    railCode: "edfali",
    collectionMode: "OTP_PULL",
    shape: "otp",
    scenario: "timeout_on_confirm",
    expectedAttemptStatus: ["UNKNOWN", "FAILED", "AWAITING_CUSTOMER"],
  },
  {
    id: "edfali-refund",
    description: "Edfali success followed by a full Sandbox refund",
    railCode: "edfali",
    collectionMode: "OTP_PULL",
    shape: "otp",
    scenario: "healthy",
    refund: true,
    expectedAttemptStatus: ["SUCCEEDED", "PARTIALLY_REFUNDED", "REFUNDED"],
  },
  {
    id: "edfali-chargeback",
    description: "Edfali success followed by the Sandbox dispute/chargeback intake",
    railCode: "edfali",
    collectionMode: "OTP_PULL",
    shape: "otp",
    scenario: "healthy",
    dispute: true,
    expectedAttemptStatus: ["DISPUTED"],
  },
  {
    id: "mobicash-otp",
    description: "MobiCash HYBRID rail completed through OTP_PULL",
    railCode: "mobicash",
    collectionMode: "HYBRID",
    shape: "otp",
    subMode: "OTP_PULL",
    scenario: "healthy",
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "yussor-otp",
    description: "Yussor Pay HYBRID rail completed through OTP_PULL",
    railCode: "yussor",
    collectionMode: "HYBRID",
    shape: "otp",
    subMode: "OTP_PULL",
    scenario: "healthy",
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "sahara-otp",
    description: "Sahara Pay HYBRID rail completed through OTP_PULL",
    railCode: "sahara",
    collectionMode: "HYBRID",
    shape: "otp",
    subMode: "OTP_PULL",
    scenario: "healthy",
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "moamalat-embedded",
    description: "Moamalat card lightbox (documented, not runnable from the seeded emulator)",
    railCode: "moamalat_card",
    fakeRailsRailCode: "moamalat",
    collectionMode: "EMBEDDED",
    shape: "embedded",
    scenario: "healthy",
    simulateApproval: true,
    expectedAttemptStatus: ["SUCCEEDED"],
    skipReason:
      "the lightbox transaction is created by the browser SDK and the emulator's inquiry body has no " +
      "Approved field for the blueprint's assert-approved VERIFY step",
  },
  {
    id: "mpgs-embedded",
    description: "MPGS hosted session (documented, not runnable from the seeded emulator)",
    railCode: "mpgs",
    collectionMode: "EMBEDDED",
    shape: "embedded",
    scenario: "healthy",
    simulateApproval: true,
    expectedAttemptStatus: ["SUCCEEDED"],
    skipReason:
      "the blueprint's VERIFY assert requires status CAPTURED; the emulator's generic inquiry returns PAID",
  },
  {
    id: "lypay-qr",
    description: "CBL LYPay QR/push approved in the emulated wallet",
    railCode: "lypay",
    fakeRailsRailCode: "ly_pay",
    collectionMode: "QR_DISPLAY",
    shape: "qr",
    scenario: "healthy",
    simulateApproval: true,
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "evo-pay-qr",
    description: "Evo Pay QR/push approved in the emulated wallet",
    railCode: "evo_pay",
    fakeRailsRailCode: "evopay",
    collectionMode: "REDIRECT",
    shape: "qr",
    scenario: "healthy",
    simulateApproval: true,
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "mypay-redirect",
    description: "MyPay hosted checkout approved through the signed callback",
    railCode: "mypay",
    collectionMode: "REDIRECT",
    shape: "redirect",
    scenario: "healthy",
    simulateApproval: true,
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "tlync-redirect",
    description: "Tadawul T-LYNC hosted checkout approved through the signed callback",
    railCode: "tlync",
    collectionMode: "REDIRECT",
    shape: "redirect",
    scenario: "healthy",
    simulateApproval: true,
    expectedAttemptStatus: ["SUCCEEDED"],
  },
  {
    id: "onepay-otp",
    description: "OnePay HYBRID rail (documented, not runnable from the seed)",
    railCode: "onepay",
    collectionMode: "HYBRID",
    shape: "otp",
    subMode: "OTP_PULL",
    scenario: "healthy",
    expectedAttemptStatus: ["SUCCEEDED"],
    skipReason:
      "gateway auth is MUTUAL_TLS and seedFakeRails deliberately does not invent client certificates",
  },
  {
    id: "neompay-push",
    description: "NeomPay PUSH_APPROVAL rail (documented, not runnable from the seed)",
    railCode: "neompay_wallet",
    fakeRailsRailCode: "neompay",
    collectionMode: "HYBRID",
    shape: "push",
    subMode: "PUSH_APPROVAL",
    scenario: "healthy",
    simulateApproval: true,
    expectedAttemptStatus: ["SUCCEEDED"],
    skipReason:
      "gateway auth is MUTUAL_TLS and seedFakeRails deliberately does not invent client certificates",
  },
] as const;

/** Rail/shape coverage matrix, including the journeys that are documented but skipped. */
export interface RailCoverage {
  railCode: string;
  collectionMode: string | null;
  shape: JourneyShape;
  journey: string;
  runnable: boolean;
  reason?: string;
}

export const RAIL_COVERAGE: readonly RailCoverage[] = JOURNEY_MATRIX.map((journey) => ({
  railCode: journey.railCode,
  collectionMode: journey.collectionMode ?? null,
  shape: journey.shape,
  journey: journey.id,
  runnable: journey.skipReason === undefined,
  ...(journey.skipReason === undefined ? {} : { reason: journey.skipReason }),
}));

/** Journeys the runner should execute by default for `--journeys all`. */
export const runnableJourneys = (): JourneyDefinition[] =>
  JOURNEY_MATRIX.filter((journey) => journey.skipReason === undefined);

export const journeyById = (id: string): JourneyDefinition => {
  const found = JOURNEY_MATRIX.find((entry) => entry.id === id);
  if (!found) {
    throw new Error(
      `PARITY_JOURNEY_UNKNOWN: ${id} (known: ${JOURNEY_MATRIX.map((entry) => entry.id).join(", ")})`,
    );
  }
  return found;
};

/** True when the journey is documented but cannot run against the seeded emulator. */
export const journeySkipReason = (journey: JourneyDefinition): string | undefined =>
  journey.skipReason;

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
  shape: JourneyShape;
  collectionMode: string | null;
  clientAction: string | null;
  attemptId: string | null;
  adjustmentId: string | null;
  disputeId: string | null;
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

export interface VisibleRail {
  code: string;
  collectionMode: string | null;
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
        collectionMode: stringValue(rail.collectionMode),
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

const luhnCheckDigit = (digits: string): string => {
  let sum = 0;
  let double = true;
  for (let index = digits.length - 1; index >= 0; index -= 1) {
    let digit = Number(digits[index]);
    if (!Number.isInteger(digit)) return "";
    if (double) {
      digit *= 2;
      if (digit > 9) digit -= 9;
    }
    sum += digit;
    double = !double;
  }
  return String((10 - (sum % 10)) % 10);
};

/** A deterministic numeric sample of the length the field declares (Luhn-valid when asked). */
const numericSample = (length: number, luhn: boolean): string => {
  const digits = Math.max(2, Math.min(19, length));
  const base = "4".padEnd(digits - 1, "0");
  return luhn ? `${base}${luhnCheckDigit(base)}` : "1".repeat(digits);
};

const fieldLength = (field: Record<string, unknown>): number => {
  if (typeof field.minLength === "number" && typeof field.maxLength === "number") {
    return field.minLength === field.maxLength ? field.minLength : field.minLength;
  }
  if (typeof field.maxLength === "number") return field.maxLength;
  if (typeof field.minLength === "number") return field.minLength;
  return 16;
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
  if (inputType === "card" || inputType === "pan" || key.includes("card") || key.includes("pan")) {
    const luhn = String(field.checksum ?? "").toUpperCase() === "LUHN";
    return ["4111111111111111", numericSample(fieldLength(field), luhn)];
  }
  if (inputType === "email" || key.includes("email")) {
    return ["parity@example.com", "owner@parity.example"];
  }
  if (inputType === "numeric" || key.includes("wallet") || key.includes("account")) {
    return [
      numericSample(fieldLength(field), false),
      "1234567",
      "123456789",
      "1",
      "100",
      "1000000",
    ];
  }
  if (typeof field.minLength === "number" || typeof field.maxLength === "number") {
    const length = Math.max(1, fieldLength(field));
    return ["PARITYTEST".slice(0, length), "T".repeat(length), "1".repeat(length)];
  }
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
      if (field.required === true) {
        throw new Error(
          `PARITY_RAIL_FIELD_UNSUPPORTED: ${rail.code}.${key} has no sample that satisfies its rule`,
        );
      }
      // Optional fields are best-effort: a rail may expose a card/mobile alternative and the
      // shopper is free to leave one blank. Submitting a value that fails its own regex would
      // reject the payment before the gateway is reached.
      continue;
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
    "disputeId",
    "journalEntryId",
    "reference",
    "providerReference",
    "networkReference",
    "clientSecret",
    "testToken",
    "testTokenWarning",
    "apiToken",
    "transactionId",
    "redirectUrl",
    "qrPayload",
    "deepLinkUrl",
  ],
  dropPaths: ["clientAction"],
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

const TERMINAL_ATTEMPT_STATUSES = new Set([
  "SUCCEEDED",
  "FAILED",
  "CANCELLED",
  "EXPIRED",
  "REFUNDED",
  "PARTIALLY_REFUNDED",
  "DISPUTED",
  "UNKNOWN",
]);

const PENDING_ATTEMPT_STATUSES = new Set([
  "CREATED",
  "INITIATING",
  "AWAITING_CUSTOMER",
  "AUTHORIZING",
  "VERIFYING",
]);

const delay = (ms: number): Promise<void> =>
  new Promise((resolve) => {
    setTimeout(resolve, ms);
  });

const attemptStatusOf = (body: unknown): string | null => {
  const record = asRecord(body);
  return stringValue(record.status) ?? stringValue(record.attemptStatus);
};

const clientActionTypeOf = (body: unknown): string | null => {
  const action = asRecord(asRecord(body).clientAction);
  return stringValue(action.type) ?? stringValue(action.kind);
};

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

  const pushSynthetic = (step: {
    name: string;
    method: string;
    path: string;
    status: number;
    body: unknown;
  }): JourneyHttpStep => {
    const bodyText = JSON.stringify(step.body);
    const record: JourneyHttpStep = {
      name: step.name,
      method: step.method,
      path: step.path,
      status: step.status,
      headers: { "content-type": "application/json" },
      bodyText,
      body: step.body,
    };
    steps.push(record);
    return record;
  };

  const observation: JourneyObservation = {
    journey: journey.id,
    side: side.label,
    railCode: journey.railCode,
    shape: journey.shape,
    collectionMode: journey.collectionMode ?? null,
    clientAction: null,
    attemptId: null,
    adjustmentId: null,
    disputeId: null,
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
    if (journey.collectionMode && rail.collectionMode && journey.collectionMode !== rail.collectionMode) {
      throw new Error(
        `PARITY_RAIL_MODE_MISMATCH: ${journey.railCode} is ${rail.collectionMode}, ` +
          `the journey expects ${journey.collectionMode}`,
      );
    }
    observation.collectionMode = rail.collectionMode;
    const formData = buildJourneyFormData(rail);
    const idempotencyKey = `parity_${journey.id.replace(/[^a-z0-9]+/gi, "_")}_${side.label}_${Date.now().toString(36)}`;

    const initiateStep = await push({
      name: "initiate",
      method: "POST",
      path: `/internal/checkout/pay/${side.linkKey}/initiate`,
      channel: "checkout",
      body: {
        railCode: journey.railCode,
        ...(journey.subMode ? { subMode: journey.subMode } : {}),
        formData,
        idempotencyKey,
      },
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
    observation.clientAction = clientActionTypeOf(initiate);

    const findTransaction = () =>
      fakeRails.findTransaction({
        reference,
        ...(journey.fakeRailsRailCode ? { railCode: journey.fakeRailsRailCode } : {}),
      });
    let fakeTransaction: FakeRailsTransaction | null = await findTransaction();
    if (fakeTransaction) {
      observation.fakeRails = {
        status: fakeTransaction.status,
        amountLyd: fakeTransaction.amountLyd,
        railCode: fakeTransaction.railCode,
      };
    }

    const attemptLogHeaders: Record<string, string> = {
      accept: "application/json",
      "x-edge-service": "checkout-back",
      "x-client-user-agent": "parity-dual-db",
    };
    const pollAttempt = async (): Promise<string | null> => {
      const response = await side.request({
        method: "GET",
        path: `/internal/checkout/pay/${side.linkKey}/logs/${attemptId}`,
        headers: attemptLogHeaders,
        channel: "checkout",
        timeoutMs: 20_000,
      });
      return attemptStatusOf(jsonBody(response.bodyText));
    };
    const readAttempt = async (): Promise<JourneyHttpStep> =>
      push({
        name: "attempt log",
        method: "GET",
        path: `/internal/checkout/pay/${side.linkKey}/logs/${attemptId}`,
        channel: "checkout",
      });

    if (journey.shape === "otp") {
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
      const logStep = await readAttempt();
      observation.attemptStatus = attemptStatusOf(logStep.body);
    } else {
      // Async rails (embedded lightbox, hosted redirect, QR/push): the payer approves in the
      // emulated app/page. The emulator dispatches its signed webhook to the mTLS bridge, which is
      // the completion path; no payer-side confirm exists for these rails. Calling confirm would
      // run local settlement reconciliation for a rail that has no remote inquiry and could
      // demote the attempt to UNKNOWN before the callback arrives.
      if (!fakeTransaction) {
        throw new Error(
          `PARITY_FAKE_TX_NOT_FOUND: ${journey.railCode} did not create a Fake Rails transaction`,
        );
      }
      if (journey.simulateApproval === true) {
        const action = "APPROVE_PUSH_OR_QR" as const;
        await fakeRails.simulateAction(reference, action);
        pushSynthetic({
          name: "approve in emulated app",
          method: "CONTROL",
          path: "/control/checkout-helper/:reference/simulate-action",
          status: 200,
          body: { ok: true, action },
        });
      }
      const settleDeadline = Date.now() + (journey.settleTimeoutMs ?? 25_000);
      let status = await pollAttempt();
      while (
        status !== null
        && PENDING_ATTEMPT_STATUSES.has(status)
        && Date.now() < settleDeadline
      ) {
        await delay(300);
        status = await pollAttempt();
      }
      const logStep = await readAttempt();
      observation.attemptStatus = attemptStatusOf(logStep.body) ?? status;
      if (!TERMINAL_ATTEMPT_STATUSES.has(observation.attemptStatus ?? "")) {
        observation.error =
          `PARITY_JOURNEY_NOT_SETTLED: ${journey.id} on ${side.label} is ` +
          `${observation.attemptStatus ?? "<missing>"} after ${journey.settleTimeoutMs ?? 25_000} ms`;
      }
    }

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

    if (journey.dispute) {
      const disputeStep = await push({
        name: "simulate dispute",
        method: "POST",
        path: `/internal/sandbox/merchant/payments/${attemptId}/simulate-dispute`,
        channel: "merchant",
        body: { reasonCode: "PARITY_CHARGEBACK" },
      });
      observation.disputeId = stringValue(asRecord(disputeStep.body).disputeId);
      const logStep = await readAttempt();
      observation.attemptStatus = attemptStatusOf(logStep.body) ?? observation.attemptStatus;
    }

    // Refresh the emulator view after the settlement so both sides compare the same fields.
    fakeTransaction = await findTransaction();
    if (fakeTransaction) {
      observation.fakeRails = {
        status: fakeTransaction.status,
        amountLyd: fakeTransaction.amountLyd,
        railCode: fakeTransaction.railCode,
      };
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
  if (a.shape !== b.shape) {
    dbDifferences.push({ path: "/shape", kind: "value", left: a.shape, right: b.shape });
  }
  if (a.collectionMode !== b.collectionMode) {
    dbDifferences.push({
      path: "/collectionMode",
      kind: "value",
      left: a.collectionMode,
      right: b.collectionMode,
    });
  }
  if (a.clientAction !== b.clientAction) {
    dbDifferences.push({
      path: "/clientAction",
      kind: "value",
      left: a.clientAction,
      right: b.clientAction,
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
  if ((a.disputeId === null) !== (b.disputeId === null)) {
    dbDifferences.push({
      path: "/dispute",
      kind: "value",
      left: a.disputeId === null ? "missing" : "created",
      right: b.disputeId === null ? "missing" : "created",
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

export interface RailMatrixRow {
  journey: string;
  railCode: string;
  collectionMode: string | null;
  shape: JourneyShape;
  skipped: boolean;
  skipReason: string | null;
  tsStatus: string | null;
  rsStatus: string | null;
  tsError: string | null;
  rsError: string | null;
  passed: boolean;
}

/** One pass/fail row per journey, used by the JSON and Markdown report. */
export const railMatrixRows = (
  journeys: readonly JourneyDefinition[],
  comparisons: readonly JourneyComparison[],
): RailMatrixRow[] => {
  const byId = new Map(comparisons.map((comparison) => [comparison.journey, comparison]));
  return journeys.map((journey) => {
    const comparison = byId.get(journey.id);
    const documentedSkip = journey.skipReason;
    const notSelected = comparison === undefined && documentedSkip === undefined;
    const skipped = documentedSkip !== undefined || notSelected;
    return {
      journey: journey.id,
      railCode: journey.railCode,
      collectionMode: journey.collectionMode ?? null,
      shape: journey.shape,
      skipped,
      skipReason:
        documentedSkip ?? (notSelected ? "not selected in this run" : null),
      tsStatus: comparison?.sideA.attemptStatus ?? null,
      rsStatus: comparison?.sideB.attemptStatus ?? null,
      tsError: comparison?.sideA.error ?? null,
      rsError: comparison?.sideB.error ?? null,
      passed: skipped ? true : (comparison?.passed ?? false),
    };
  });
};
