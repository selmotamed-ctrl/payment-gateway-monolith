import { describe, expect, test } from "bun:test";
import {
  JOURNEY_MATRIX,
  RAIL_COVERAGE,
  applyJourneyScenario,
  buildJourneyFormData,
  compareJourneyObservations,
  executeJourney,
  journeyById,
  railMatrixRows,
  type JourneyObservation,
  type JourneySide,
} from "./journeys";
import type { FakeRailsHandle } from "./fake-rails-launcher";

const UUID_A = "11111111-1111-4111-8111-111111111111";
const UUID_B = "22222222-2222-4222-8222-222222222222";

const edfaliFields = [
  {
    key: "customer_mobile",
    inputType: "phone",
    regex: "^09[0-9]{8}$",
    minLength: 10,
    maxLength: 10,
    required: true,
  },
  {
    key: "otp",
    inputType: "otp",
    regex: "^[0-9]{4}$",
    minLength: 4,
    maxLength: 4,
    required: true,
  },
];

const sadadFields = [
  ...edfaliFields.map((field) =>
    field.key === "customer_mobile" ? { ...field, regex: "^091[0-9]{7}$" } : field,
  ),
  {
    key: "birth_year",
    inputType: "text",
    regex: "^(19[2-9][0-9]|20[01][0-9])$",
    minLength: 4,
    maxLength: 4,
    required: true,
  },
];

const fakeRails = (overrides: Partial<FakeRailsHandle> = {}): FakeRailsHandle =>
  ({
    baseUrl: "http://127.0.0.1:1",
    port: 1,
    dataDir: "/tmp",
    secrets: {
      adminUser: "tester",
      adminPassword: "x".repeat(32),
      jwtSecret: "x".repeat(32),
      seederToken: "x".repeat(32),
      controlToken: "x".repeat(32),
    },
    request: async () => ({ status: 200, bodyText: "{}" }),
    setPreset: async () => undefined,
    putScenario: async () => undefined,
    resetScenarios: async () => undefined,
    findTransaction: async () => ({
      id: UUID_A,
      railCode: "edfali",
      ourReference: "PARITY-REF-1",
      status: "AWAITING_ACTION",
      expectedOtp: "1234",
      amountLyd: "125.0000",
      createdAt: "2026-11-29T10:00:00.000Z",
    }),
    checkoutHelper: async () => null,
    simulateAction: async () => undefined,
    logs: () => [],
    stop: async () => undefined,
    ...overrides,
  }) as FakeRailsHandle;

const makeRequest = (input: {
  linkFields?: unknown[];
  initiateStatus?: number;
  confirmStatus?: number;
  logStatus?: string;
  refuseOtp?: string;
  railMode?: string;
  railCode?: string;
  clientAction?: string;
  statusAfterSimulation?: string;
}) => {
  const calls: string[] = [];
  let simulated = false;
  let logReads = 0;
  const request: JourneySide["request"] = async (step) => {
    calls.push(`${step.method} ${step.path}`);
    if (step.path.endsWith("/initiate")) {
      return {
        status: input.initiateStatus ?? 201,
        headers: { "content-type": "application/json" },
        bodyText: JSON.stringify({
          attemptId: UUID_A,
          reference: "PARITY-REF-1",
          ...(input.clientAction ? { clientAction: { type: input.clientAction, payload: {} } } : {}),
        }),
      };
    }
    if (step.path.endsWith("/confirm")) {
      return {
        status: input.confirmStatus ?? 200,
        headers: { "content-type": "application/json" },
        bodyText: JSON.stringify({ attemptId: UUID_A, status: "SUCCEEDED" }),
      };
    }
    if (step.path.includes("/simulate-dispute")) {
      return {
        status: 201,
        headers: { "content-type": "application/json" },
        bodyText: JSON.stringify({ ok: true, disputeId: UUID_B, attemptId: UUID_A }),
      };
    }
    if (step.path.includes("/refund")) {
      return {
        status: 201,
        headers: { "content-type": "application/json" },
        bodyText: JSON.stringify({ adjustmentId: UUID_B, state: "EXECUTED" }),
      };
    }
    if (step.path.includes("/logs/")) {
      logReads += 1;
      return {
        status: 200,
        headers: { "content-type": "application/json" },
        bodyText: JSON.stringify({
          attemptId: UUID_A,
          status: simulated || logReads > 2 ? "SUCCEEDED" : input.logStatus ?? "SUCCEEDED",
        }),
      };
    }
    return {
      status: 200,
      headers: { "content-type": "application/json" },
      bodyText: JSON.stringify({
        visibleRails: [
          {
            code: input.railCode ?? "edfali",
            collectionMode: input.railMode ?? "OTP_PULL",
            fields: input.linkFields ?? edfaliFields,
          },
          { code: "sadad", collectionMode: "OTP_PULL", fields: sadadFields },
        ],
      }),
    };
  };
  return {
    request,
    calls,
    markSimulated: () => {
      simulated = true;
    },
  };
};

const side = (request: JourneySide["request"]): JourneySide => ({
  label: "ts",
  linkKey: "sbx_parity_link_1",
  merchantId: UUID_A,
  adminToken: "admin-token",
  merchantToken: "merchant-token",
  request,
});

const snapshotWithStatus = (status: string) => async () => ({
  attempt: {
    status,
    substatus: null,
    canonicalError: null,
    currency: "LYD",
    mode: "OTP_PULL",
    env: "SANDBOX",
    requestedAmount: "125.0000",
    surchargeAmount: "0.0000",
    totalChargedAmount: "125.0000",
    settledAmount: status === "SUCCEEDED" ? "125.0000" : null,
    gatewayFeeAmount: "0.0000",
    platformCommissionAmount: "0.0000",
    netMerchantAmount: "125.0000",
    otpAttempts: 1,
    pointOfNoReturn: true,
  },
  adjustments: [],
  disputes: [],
  journals: [],
  outbox: [],
  audit: [],
});

describe("journey matrix", () => {
  test("covers the required fake-rail journeys", () => {
    const ids = JOURNEY_MATRIX.map((journey) => journey.id);
    expect(ids).toContain("edfali-success");
    expect(ids).toContain("edfali-wrong-otp");
    expect(ids).toContain("sadad-success");
    expect(ids).toContain("edfali-timeout");
    expect(ids).toContain("edfali-decline");
    expect(ids).toContain("edfali-refund");
    expect(ids).toContain("edfali-chargeback");
    expect(journeyById("edfali-refund").refund).toBe(true);
    expect(journeyById("edfali-chargeback").dispute).toBe(true);
  });

  test("covers every seeded Fake Rails shape", () => {
    const shapes = new Set(JOURNEY_MATRIX.map((journey) => journey.shape));
    expect([...shapes].sort()).toEqual(["embedded", "otp", "push", "qr", "redirect"]);
    const railCodes = new Set(RAIL_COVERAGE.map((row) => row.railCode));
    for (const rail of [
      "edfali",
      "sadad",
      "mobicash",
      "yussor",
      "sahara",
      "moamalat_card",
      "mpgs",
      "lypay",
      "evo_pay",
      "mypay",
      "tlync",
    ]) {
      expect(railCodes.has(rail)).toBe(true);
    }
    expect(RAIL_COVERAGE.find((row) => row.railCode === "onepay")?.runnable).toBe(false);
    expect(RAIL_COVERAGE.find((row) => row.railCode === "neompay_wallet")?.runnable).toBe(false);
  });

  test("builds form data from the rail descriptors, not a hard-coded rail table", () => {
    const edfali = buildJourneyFormData({ code: "edfali", collectionMode: "OTP_PULL", fields: edfaliFields });
    expect(edfali.customer_mobile).toBe("0912345678");
    expect(edfali.otp).toMatch(/^[0-9]{4}$/);

    const sadad = buildJourneyFormData({ code: "sadad", collectionMode: "OTP_PULL", fields: sadadFields });
    expect(sadad.customer_mobile).toBe("0912345678");
    expect(sadad.birth_year).toBe("1990");
  });

  test("satisfies PAN and numeric descriptors and skips an unsatisfiable optional field", () => {
    const hybrid = buildJourneyFormData({
      code: "mobicash",
      collectionMode: "HYBRID",
      fields: [
        {
          key: "card_number",
          inputType: "card",
          regex: "^[0-9]{7}$",
          minLength: 7,
          maxLength: 7,
          required: false,
        },
        {
          key: "wallet_id",
          inputType: "numeric",
          regex: "^[0-9]{9}$",
          minLength: 9,
          maxLength: 9,
          required: false,
        },
        { key: "impossible", regex: "^ZZZ$", required: false },
      ],
    });
    expect(hybrid.card_number).toMatch(/^[0-9]{7}$/);
    expect(hybrid.wallet_id).toMatch(/^[0-9]{9}$/);
    expect(hybrid.impossible).toBeUndefined();
  });

  test("rejects a required rail field no candidate can satisfy", () => {
    expect(() =>
      buildJourneyFormData({
        code: "edfali",
        collectionMode: "OTP_PULL",
        fields: [{ key: "impossible", regex: "^ZZZ$", required: true }],
      }),
    ).toThrow("PARITY_RAIL_FIELD_UNSUPPORTED");
  });

  test("sets deterministic scenarios", async () => {
    const calls: string[] = [];
    const rails = fakeRails({
      setPreset: async (rail, preset) => {
        calls.push(`preset ${rail} ${preset}`);
      },
      putScenario: async (rail, patch) => {
        calls.push(`put ${rail} ${JSON.stringify(patch)}`);
      },
    });
    await applyJourneyScenario(rails, journeyById("edfali-success"));
    await applyJourneyScenario(rails, journeyById("edfali-timeout"));
    await applyJourneyScenario(rails, journeyById("edfali-decline"));
    expect(calls[0]).toBe("preset edfali healthy");
    expect(calls[1]).toBe("preset edfali timeout_on_confirm");
    expect(calls[2]).toContain("put edfali ");
    expect(calls[2]).toContain("TERMINAL_DECLINE_INSUFFICIENT_FUNDS");
  });
});

describe("executeJourney", () => {
  test("runs an Edfali success and reads the database outcome", async () => {
    const { request, calls } = makeRequest({});
    const result = await executeJourney({
      journey: journeyById("edfali-success"),
      side: side(request),
      fakeRails: fakeRails(),
      snapshot: snapshotWithStatus("SUCCEEDED"),
    });
    expect(result.error).toBeUndefined();
    expect(result.observation.attemptStatus).toBe("SUCCEEDED");
    expect(result.observation.fakeRails.status).toBe("AWAITING_ACTION");
    expect(calls[0]).toBe("GET /internal/checkout/pay/sbx_parity_link_1");
    expect(calls[1]).toContain("/initiate");
    expect(calls[2]).toContain("/confirm");
    expect(calls[3]).toContain("/logs/");
    expect(result.observation.steps[1]?.status).toBe(201);
  });

  test("wrong OTP never succeeds", async () => {
    let confirmedOtp: string | null = null;
    const { request } = makeRequest({ logStatus: "AWAITING_CUSTOMER" });
    const wrapped: JourneySide["request"] = async (input) => {
      if (input.path.endsWith("/confirm")) {
        confirmedOtp = (input.body as { otp?: string }).otp ?? null;
      }
      return request(input);
    };
    const result = await executeJourney({
      journey: journeyById("edfali-wrong-otp"),
      side: side(wrapped),
      fakeRails: fakeRails(),
      snapshot: snapshotWithStatus("AWAITING_CUSTOMER"),
    });
    expect(result.error).toBeUndefined();
    expect(confirmedOtp).not.toBe("1234");
    expect(result.observation.attemptStatus).toBe("AWAITING_CUSTOMER");
  });

  test("runs the Sandbox refund after a successful payment", async () => {
    const { request, calls } = makeRequest({});
    const result = await executeJourney({
      journey: journeyById("edfali-refund"),
      side: side(request),
      fakeRails: fakeRails(),
      snapshot: snapshotWithStatus("SUCCEEDED"),
    });
    expect(result.error).toBeUndefined();
    expect(result.observation.adjustmentId).toBe(UUID_B);
    expect(calls.some((call) => call.includes("/internal/sandbox/merchant/payments/"))).toBe(true);
  });

  test("approves a QR rail in the emulator, then waits for settlement", async () => {
    const { request, calls, markSimulated } = makeRequest({
      railMode: "QR_DISPLAY",
      railCode: "lypay",
      clientAction: "SHOW_QR_OR_CODE",
    });
    const simulated: string[] = [];
    const rails = fakeRails({
      simulateAction: async (_reference, action) => {
        simulated.push(action);
        markSimulated();
      },
    });
    const result = await executeJourney({
      journey: journeyById("lypay-qr"),
      side: side(request),
      fakeRails: rails,
      snapshot: snapshotWithStatus("SUCCEEDED"),
    });
    expect(result.error).toBeUndefined();
    expect(simulated).toEqual(["APPROVE_PUSH_OR_QR"]);
    expect(result.observation.clientAction).toBe("SHOW_QR_OR_CODE");
    expect(result.observation.collectionMode).toBe("QR_DISPLAY");
    expect(result.observation.attemptStatus).toBe("SUCCEEDED");
    expect(calls.some((call) => call.startsWith("POST /internal/checkout/pay/"))).toBe(true);
    expect(result.observation.steps.some((step) => step.name === "approve in emulated app")).toBe(true);
  });

  test("opens a Sandbox dispute and records the DISPUTED outcome", async () => {
    const { request, calls } = makeRequest({});
    const result = await executeJourney({
      journey: journeyById("edfali-chargeback"),
      side: side(request),
      fakeRails: fakeRails(),
      snapshot: snapshotWithStatus("DISPUTED"),
    });
    expect(result.error).toBeUndefined();
    expect(result.observation.disputeId).toBe(UUID_B);
    expect(result.observation.attemptStatus).toBe("DISPUTED");
    expect(calls.some((call) => call.includes("/simulate-dispute"))).toBe(true);
  });

  test("reports a rail whose collection mode differs from the journey", async () => {
    const { request } = makeRequest({ railMode: "HYBRID", railCode: "lypay" });
    const result = await executeJourney({
      journey: journeyById("lypay-qr"),
      side: side(request),
      fakeRails: fakeRails(),
    });
    expect(result.error).toContain("PARITY_RAIL_MODE_MISMATCH");
  });

  test("reports a missing rail instead of inventing a request", async () => {
    const request: JourneySide["request"] = async () => ({
      status: 200,
      headers: { "content-type": "application/json" },
      bodyText: JSON.stringify({ visibleRails: [] }),
    });
    const result = await executeJourney({
      journey: journeyById("sadad-success"),
      side: side(request),
      fakeRails: fakeRails({ findTransaction: async () => null }),
    });
    expect(result.error).toContain("PARITY_RAIL_MISSING");
  });
});

const observation = (input: {
  id: string;
  reference: string;
  amount: string;
  status: string;
}): JourneyObservation => ({
  journey: "edfali-success",
  side: "ts",
  railCode: "edfali",
  shape: "otp",
  collectionMode: "OTP_PULL",
  clientAction: "SHOW_OTP_FORM",
  attemptId: input.id,
  adjustmentId: null,
  disputeId: null,
  attemptStatus: input.status,
  steps: [
    {
      name: "initiate",
      method: "POST",
      path: "/internal/checkout/pay/sbx_x/initiate",
      status: 201,
      headers: { "content-type": "application/json" },
      bodyText: JSON.stringify({
        attemptId: input.id,
        reference: input.reference,
        createdAt: "2026-11-29T10:00:00.000Z",
        amount: input.amount,
      }),
      body: {
        attemptId: input.id,
        reference: input.reference,
        createdAt: "2026-11-29T10:00:00.000Z",
        amount: input.amount,
      },
    },
  ],
  fakeRails: { status: "PAID", amountLyd: input.amount, railCode: "edfali" },
  db: {
    attempt: {
      status: input.status,
      substatus: null,
      canonicalError: null,
      currency: "LYD",
      mode: "OTP_PULL",
      env: "SANDBOX",
      requestedAmount: input.amount,
      surchargeAmount: "0.0000",
      totalChargedAmount: input.amount,
      settledAmount: input.amount,
      gatewayFeeAmount: "0.0000",
      platformCommissionAmount: "0.0000",
      netMerchantAmount: input.amount,
      otpAttempts: 1,
      pointOfNoReturn: true,
    },
    adjustments: [],
    disputes: [],
    journals: [],
    outbox: [],
    audit: [],
  },
});

describe("compareJourneyObservations", () => {
  test("ignores generated ids, references and clocks but not money", () => {
    const left = observation({ id: UUID_A, reference: "REF-A", amount: "125.0000", status: "SUCCEEDED" });
    const right = observation({ id: UUID_B, reference: "REF-B", amount: "125.0000", status: "SUCCEEDED" });
    right.side = "rs";
    const equal = compareJourneyObservations(journeyById("edfali-success"), left, right);
    expect(equal.passed).toBe(true);

    const changed = observation({ id: UUID_B, reference: "REF-B", amount: "126.0000", status: "SUCCEEDED" });
    changed.side = "rs";
    const diff = compareJourneyObservations(journeyById("edfali-success"), left, changed);
    expect(diff.passed).toBe(false);
    expect(diff.differences.some((entry) => entry.path.toLowerCase().includes("amount"))).toBe(true);
  });

  test("a different terminal status is a difference", () => {
    const left = observation({ id: UUID_A, reference: "REF-A", amount: "125.0000", status: "SUCCEEDED" });
    const right = observation({ id: UUID_B, reference: "REF-B", amount: "125.0000", status: "FAILED" });
    right.side = "rs";
    const diff = compareJourneyObservations(journeyById("edfali-success"), left, right);
    expect(diff.passed).toBe(false);
    expect(diff.dbDifferences.some((entry) => entry.path === "/attemptStatus")).toBe(true);
  });

  test("the rail matrix marks documented skips without failing them", () => {
    const left = observation({ id: UUID_A, reference: "REF-A", amount: "125.0000", status: "SUCCEEDED" });
    const right = observation({ id: UUID_B, reference: "REF-B", amount: "125.0000", status: "SUCCEEDED" });
    right.side = "rs";
    const comparison = compareJourneyObservations(journeyById("edfali-success"), left, right);
    const rows = railMatrixRows(JOURNEY_MATRIX, [comparison]);
    const edfali = rows.find((row) => row.journey === "edfali-success");
    const sadad = rows.find((row) => row.journey === "sadad-success");
    const onepay = rows.find((row) => row.journey === "onepay-otp");
    expect(edfali?.passed).toBe(true);
    expect(sadad?.skipped).toBe(true);
    expect(sadad?.skipReason).toBe("not selected in this run");
    expect(onepay?.skipped).toBe(true);
    expect(onepay?.passed).toBe(true);
    expect(onepay?.skipReason).toContain("MUTUAL_TLS");
  });
});
