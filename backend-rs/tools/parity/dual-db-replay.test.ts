import { describe, expect, test } from "bun:test";
import {
  assertMatrixInventory,
  buildReadMatrix,
  compareMatrixCase,
  parseDualDbCli,
  resolveSelectedJourneys,
  seedSandboxDemo,
  type MatrixCase,
} from "./dual-db-replay";
import {
  adminDatabaseUrl,
  databaseNameFromUrl,
  sanitizeScratchPrefix,
  scratchDatabaseNames,
  scratchDatabaseUrl,
} from "./scratch-db";
import { redactReport, redactText } from "./redact";
import type { CoreHandle } from "./core-launcher";

const UUID = "11111111-1111-4111-8111-111111111111";

describe("dual-db CLI", () => {
  test("defaults to the Edfali success journey and no database source", () => {
    const options = parseDualDbCli([]);
    expect(options.journeys).toEqual(["edfali-success"]);
    expect(options.reportDir).toContain("parity/report");
    expect(options.skipMigrate).toBe(false);
    expect(options.implementationA).toBe("ts");
    expect(options.implementationB).toBe("rs");
  });

  test("parses the implementation pair and the ts-vs-ts convenience flag", () => {
    expect(parseDualDbCli(["--a-impl", "rs", "--b-impl", "rs"]).implementationA).toBe("rs");
    const selfCheck = parseDualDbCli(["--ts-vs-ts"]);
    expect(selfCheck.implementationA).toBe("ts");
    expect(selfCheck.implementationB).toBe("ts");
    expect(() => parseDualDbCli(["--a-impl", "x"])).toThrow("--a-impl must be ts or rs");
  });

  test("parses databases, journeys, report overrides and guards", () => {
    const options = parseDualDbCli([
      "--a-db",
      "postgresql://user:pass@127.0.0.1:5432/a",
      "--b-db",
      "postgresql://user:pass@127.0.0.1:5432/b",
      "--journeys",
      "all",
      "--keep-db",
      "--json=/tmp/dual.json",
      "--timeout",
      "1000",
      "--verbose",
    ]);
    expect(options.aDb).toContain("/a");
    expect(options.bDb).toContain("/b");
    expect(options.journeys).toEqual(["all"]);
    expect(options.keepDatabases).toBe(true);
    expect(options.jsonPath).toBe("/tmp/dual.json");
    expect(options.timeoutMs).toBe(1000);
    expect(options.verbose).toBe(true);
  });

  test("rejects an unknown option", () => {
    expect(() => parseDualDbCli(["--nope"])).toThrow("unknown option");
  });

  test("all selects runnable journeys and refuses a documented skip", () => {
    const all = resolveSelectedJourneys(["all"]);
    expect(all).toContain("edfali-success");
    expect(all).toContain("lypay-qr");
    expect(all).not.toContain("onepay-otp");
    expect(all).not.toContain("neompay-push");
    expect(all).not.toContain("moamalat-embedded");
    expect(all).not.toContain("mpgs-embedded");
    expect(() => resolveSelectedJourneys(["onepay-otp"])).toThrow("PARITY_JOURNEY_SKIPPED");
  });
});

describe("scratch database identities", () => {
  test("derives the maintenance URL and database names", () => {
    const template = "postgresql://user:pass@127.0.0.1:5432/parity_template?sslmode=disable";
    expect(databaseNameFromUrl(template)).toBe("parity_template");
    const admin = adminDatabaseUrl(template);
    expect(admin).toContain("/postgres");
    expect(admin).toContain("sslmode=disable");
    expect(scratchDatabaseUrl(template, "pg_parity_x_a")).toContain("/pg_parity_x_a");
  });

  test("sanitises prefixes and keeps identifiers under the PostgreSQL limit", () => {
    expect(sanitizeScratchPrefix("My Test Run!")).toMatch(/^pg_parity_[a-z0-9_]+$/);
    const names = scratchDatabaseNames("pg_parity", "20261129120000");
    expect(names.a).not.toBe(names.b);
    expect(names.a.length).toBeLessThanOrEqual(63);
    expect(names.b.length).toBeLessThanOrEqual(63);
    expect(names.a).toMatch(/^pg_parity_[a-z0-9_]+_a$/);
  });
});

describe("read matrix", () => {
  const input = {
    adminToken: "admin-token",
    merchantToken: "merchant-token",
    merchantId: UUID,
    linkKey: "sbx_parity_link_1",
    requestTag: "test",
  };

  test("includes health, unauthenticated 401, admin/merchant reads and the link view", () => {
    const cases = buildReadMatrix(input);
    const names = cases.map((entry) => entry.name);
    expect(names).toContain("health");
    expect(names).toContain("merchant list without a session");
    expect(names).toContain("admin merchants");
    expect(names).toContain("admin merchant detail");
    expect(names).toContain("sandbox studio overview");
    expect(names).toContain("sandbox checkout link view");

    const unauth = cases.find((entry) => entry.name === "merchant list without a session")!;
    expect(unauth.expectStatus).toEqual([401]);
    expect(unauth.headers?.authorization).toBeUndefined();

    const detail = cases.find((entry) => entry.name === "admin merchant detail")!;
    expect(detail.path).toContain(UUID);
    expect(detail.inventoryPath).toBe("/internal/admin/merchants/:id");
  });

  test("every matrix path exists in the committed inventory", () => {
    expect(() => assertMatrixInventory(buildReadMatrix(input))).not.toThrow();
  });

  test("compares status/body and ignores volatile fields", () => {
    const entry: MatrixCase = {
      name: "health",
      method: "GET",
      path: "/health",
      channel: "checkout",
      expectStatus: [200],
      headers: {},
      normalize: { dropKeys: ["implementation"] },
    };
    const left = {
      status: 200,
      headers: { "content-type": "application/json" },
      bodyText: JSON.stringify({
        status: "ok",
        implementation: "ts",
        createdAt: "2026-11-29T10:00:00.000Z",
        requestId: UUID,
      }),
    };
    const right = {
      status: 200,
      headers: { "content-type": "application/json" },
      bodyText: JSON.stringify({
        status: "ok",
        implementation: "rust",
        createdAt: "2026-11-29T10:00:01.000Z",
        requestId: UUID,
      }),
    };
    expect(compareMatrixCase(entry, left, right).passed).toBe(true);

    const changed = {
      ...right,
      status: 503,
      bodyText: JSON.stringify({ status: "degraded" }),
    };
    expect(compareMatrixCase(entry, left, changed).passed).toBe(false);
  });
});

describe("seed demo + redaction", () => {
  test("extracts link keys from the endpoint response", async () => {
    const core = {
      request: async () => ({
        status: 201,
        headers: { "content-type": "application/json" },
        bodyText: JSON.stringify({
          ok: true,
          linkKey: "sbx_first",
          linkKeys: ["sbx_first", "sbx_second"],
          testToken: "pg_test_secret_value",
        }),
      }),
    } as unknown as CoreHandle;
    const result = await seedSandboxDemo(core, "merchant-token");
    expect(result.status).toBe(201);
    expect(result.linkKeys).toEqual(["sbx_first", "sbx_second"]);
  });

  test("reports never keep tokens, passwords, e-mails or phones", () => {
    const dirty = {
      authorization: "Bearer abcdefghijklmnop",
      email: "alice@example.com",
      phone: "0912345678",
      nested: { expectedOtp: "1234", testToken: "pg_test_secret" },
      database: "postgresql://user:secret@127.0.0.1:5432/parity",
      note: "call alice@example.com or 0912345678",
    };
    const clean = redactReport(dirty) as Record<string, unknown>;
    expect(clean.authorization).toBe("<redacted>");
    expect(clean.email).toBe("al***@example.com");
    expect(clean.phone).toBe("*******5678");
    expect((clean.nested as Record<string, unknown>).expectedOtp).toBe("<redacted>");
    expect((clean.nested as Record<string, unknown>).testToken).toBe("<redacted>");
    expect(String(clean.database)).not.toContain("secret");
    expect(String(clean.database)).toContain("***@");
    expect(String(clean.note)).not.toContain("alice@example.com");
    expect(String(clean.note)).not.toContain("0912345678");
    expect(redactText("Bearer abcdefghijklmnop")).toBe("Bearer <redacted>");
  });
});
