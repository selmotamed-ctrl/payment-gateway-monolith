import { describe, expect, test } from "bun:test";
import {
  assertWriteGuards,
  captureValue,
  compareWriteResults,
  expandWriteStep,
  interpolateString,
  interpolateValue,
  loadWriteScenario,
  parseWriteCli,
  runWriteReplay,
  type WriteScenario,
  type WriteStepResult,
} from "./write-replay";

const result = (overrides: Partial<WriteStepResult> = {}): WriteStepResult => {
  const body = overrides.body ?? { ok: true };
  return {
    name: "step",
    method: "POST",
    path: "/step",
    status: 200,
    headers: { "content-type": "application/json" },
    body,
    rawBody: JSON.stringify(body),
    captured: {},
    expectedStatusOk: true,
    ...overrides,
  };
};

describe("write scenario helpers", () => {
  test("interpolates variables in strings and nested bodies, leaving unknown names", () => {
    expect(interpolateString("/pay/{{link}}/{{missing}}", { link: "LNK1" })).toBe("/pay/LNK1/{{missing}}");
    expect(interpolateValue({ a: "{{x}}", b: ["{{x}}", 1] }, { x: "y" })).toEqual({
      a: "y",
      b: ["y", 1],
    });
    expect(
      expandWriteStep(
        { method: "POST", path: "/{{id}}", headers: { "x-id": "{{id}}" }, body: { id: "{{id}}" } },
        { id: "42" },
      ),
    ).toEqual({
      method: "POST",
      path: "/42",
      headers: { "x-id": "42" },
      body: { id: "42" },
    });
  });

  test("captures status, headers and nested JSON", () => {
    const response = {
      status: 201,
      headers: { "x-attempt": "ATT-1" },
      body: { attempt: { id: "ATT-1" }, items: [{ ref: "R1" }] },
      rawBody: "{}",
    };
    expect(captureValue(response, "status")).toBe("201");
    expect(captureValue(response, "header:x-attempt")).toBe("ATT-1");
    expect(captureValue(response, "attempt.id")).toBe("ATT-1");
    expect(captureValue(response, "items.0.ref")).toBe("R1");
    expect(captureValue(response, "missing.path")).toBeUndefined();
  });

  test("compares statuses, captured values and normalized bodies", () => {
    const scenario: WriteScenario = {
      name: "s",
      steps: [
        { method: "POST", path: "/one", capture: { id: "id" } },
        { method: "POST", path: "/two", body: { id: "{{id}}" } },
      ],
    };
    const left = [
      result({ captured: { id: "A" }, body: { id: "A" } }),
      result({ body: { ok: true } }),
    ];
    const equal = compareWriteResults(scenario, left, left.map((entry) => ({ ...entry })));
    expect(equal.every((step) => step.passed)).toBe(true);

    const right = [
      result({ status: 500, captured: { id: "B" }, body: { id: "B" } }),
      result({ body: { ok: false } }),
    ];
    const different = compareWriteResults(scenario, left, right);
    expect(different.every((step) => !step.passed)).toBe(true);
    expect(different[0]!.captured.id).toEqual({ a: "A", b: "B" });
  });

  test("guards refuse the same service, the source database and a missing confirmation", () => {
    const valid = {
      a: "http://ts:5101",
      b: "http://rs:7101",
      aDb: "postgresql://u@db/parity_a",
      bDb: "postgresql://u@db/parity_b",
      confirmWrites: true,
    };
    expect(() => assertWriteGuards(valid)).not.toThrow();
    expect(() => assertWriteGuards({ ...valid, confirmWrites: false })).toThrow(
      "PARITY_WRITE_CONFIRMATION_REQUIRED",
    );
    expect(() => assertWriteGuards({ ...valid, b: valid.a })).toThrow("PARITY_SERVICE_SAME");
    expect(() =>
      assertWriteGuards({ ...valid, sourceDb: "postgresql://u@db/parity_a" }),
    ).toThrow("PARITY_SOURCE_DATABASE_REFUSED");
    expect(() =>
      assertWriteGuards({ ...valid, bDb: "postgresql://u@db/parity_a" }),
    ).toThrow("PARITY_DATABASE_SAME");
  });

  test("parses CLI values, including repeated scenarios and booleans", () => {
    const options = parseWriteCli([
      "--scenario",
      "x.json",
      "--a",
      "http://ts",
      "--b",
      "http://rs",
      "--a-db",
      "postgresql://u@h/a",
      "--no-db",
      "--dry-run",
    ]);
    expect(options.scenario).toBe("x.json");
    expect(options.a).toBe("http://ts");
    expect(options.b).toBe("http://rs");
    expect(options.aDb).toBe("postgresql://u@h/a");
    expect(options.noDb).toBe(true);
    expect(options.dryRun).toBe(true);
    expect(options.confirmWrites).toBe(false);
  });
});

describe("write replay runner", () => {
  const scenario: WriteScenario = {
    name: "capture-check",
    skipDb: true,
    steps: [
      {
        name: "create",
        method: "POST",
        path: "/create",
        expectStatus: [200],
        capture: { attempt_id: "attempt.id" },
      },
      {
        name: "confirm",
        method: "POST",
        path: "/confirm",
        body: { attemptId: "{{attempt_id}}" },
        expectStatus: [200],
      },
    ],
  };

  const serve = (idFor: (side: string) => string, side: string): ReturnType<typeof Bun.serve> =>
    Bun.serve({
      port: 0,
      async fetch(request) {
        const url = new URL(request.url);
        if (url.pathname === "/create") {
          return Response.json({ attempt: { id: idFor(side) } });
        }
        const body = (await request.json()) as { attemptId?: string };
        return Response.json({ ok: true, seen: body.attemptId });
      },
    });

  test("runs both sides, captures values and passes when equal", async () => {
    const a = serve(() => "ATT-1", "a");
    const b = serve(() => "ATT-1", "b");
    try {
      const report = await runWriteReplay(scenario, {
        scenario: "inline",
        a: `http://127.0.0.1:${a.port}`,
        b: `http://127.0.0.1:${b.port}`,
        noDb: true,
      });
      expect(report.summary.failed).toBe(0);
      expect(report.summary.dbChecked).toBe(false);
      expect(report.steps[0]!.captured.attempt_id).toEqual({ a: "ATT-1", b: "ATT-1" });
    } finally {
      a.stop(true);
      b.stop(true);
    }
  });

  test("fails when a captured value diverges and changes a later request", async () => {
    const a = serve(() => "ATT-A", "a");
    const b = serve(() => "ATT-B", "b");
    try {
      const report = await runWriteReplay(scenario, {
        scenario: "inline",
        a: `http://127.0.0.1:${a.port}`,
        b: `http://127.0.0.1:${b.port}`,
        noDb: true,
      });
      expect(report.summary.failed).toBeGreaterThan(0);
      expect(report.steps[1]!.differences.length).toBeGreaterThan(0);
    } finally {
      a.stop(true);
      b.stop(true);
    }
  });

  test("loads the shipped template scenario", () => {
    const loaded = loadWriteScenario("backend-rs/tests/parity-fixtures/writes");
    expect(loaded.name).toBe("checkout otp happy path");
    expect(loaded.steps.length).toBe(3);
    expect(loaded.dbRules?.tables?.payment_attempts?.keys).toEqual([
      "merchant_id",
      "link_id",
      "idempotency_key",
    ]);
  });
});
