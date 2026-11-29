import { afterAll, describe, expect, test } from "bun:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  loadReadFixtures,
  parseReadCli,
  runReadReplay,
  type ReadCase,
} from "./read-replay";

const tempDirs: string[] = [];

const tempDir = (): string => {
  const dir = fs.mkdtempSync(path.join(process.env.PARITY_TMP_DIR ?? os.tmpdir(), "pg-read-replay-"));
  tempDirs.push(dir);
  return dir;
};

const writeFixture = (dir: string, name: string, value: unknown): string => {
  const file = path.join(dir, name);
  fs.writeFileSync(file, JSON.stringify(value, null, 2), "utf8");
  return file;
};

afterAll(() => {
  for (const dir of tempDirs) fs.rmSync(dir, { recursive: true, force: true });
});

const fixture = (cases: ReadCase[]): { surface: "edge"; cases: ReadCase[] } => ({
  surface: "edge",
  cases,
});

const serve = (body: () => unknown, status = 200): ReturnType<typeof Bun.serve> =>
  Bun.serve({
    port: 0,
    fetch() {
      const payload = body();
      return new Response(JSON.stringify(payload), {
        status,
        headers: { "content-type": "application/json" },
      });
    },
  });

describe("read replay fixtures", () => {
  test("rejects a write method before any request", () => {
    const dir = tempDir();
    writeFixture(dir, "edge.json", fixture([
      { name: "write", method: "POST", path: "/api/v1/x", expectStatus: [200] },
    ]));
    expect(() => loadReadFixtures({ input: dir })).toThrow("PARITY_READ_ONLY_VIOLATION");
  });

  test("loads names, status and per-case normalization", () => {
    const dir = tempDir();
    const file = writeFixture(dir, "edge.json", fixture([
      { name: "read", method: "get", path: "/api/v1/x", expectStatus: [200, 204] },
    ]));
    const fixtures = loadReadFixtures({ input: file });
    expect(fixtures).toHaveLength(1);
    expect(fixtures[0]!.cases[0]).toMatchObject({
      method: "GET",
      path: "/api/v1/x",
      expectStatus: [200, 204],
    });
  });

  test("parses the URL and TLS CLI shape", () => {
    const options = parseReadCli([
      "--a",
      "https://ts:4000",
      "--b",
      "https://rs:4010",
      "--surface",
      "core",
      "--ca",
      "ca.crt",
      "--cert",
      "client.crt",
      "--key",
      "client.key",
      "--only",
      "payments",
      "--json",
    ]);
    expect(options.a).toBe("https://ts:4000");
    expect(options.b).toBe("https://rs:4010");
    expect(options.surface).toBe("core");
    expect(options.ca).toBe("ca.crt");
    expect(options.only).toEqual(["payments"]);
    expect(options.json).toBe(true);
  });
});

describe("read replay runner", () => {
  test("passes when volatile ids and timestamps are normalized", async () => {
    const a = serve(() => ({
      id: "11111111-1111-4111-8111-111111111111",
      at: "2026-11-29T10:00:00.000Z",
      amount: "100.0000",
    }));
    const b = serve(() => ({
      id: "22222222-2222-4222-8222-222222222222",
      at: "2026-11-29T10:01:00.000Z",
      amount: "100.0000",
    }));
    const dir = tempDir();
    const file = writeFixture(dir, "edge.json", fixture([
      { name: "money", method: "GET", path: "/api/v1/x", expectStatus: [200] },
    ]));
    try {
      const report = await runReadReplay({
        a: `http://127.0.0.1:${a.port}`,
        b: `http://127.0.0.1:${b.port}`,
        fixtures: file,
        surface: "edge",
      });
      expect(report.summary.failed).toBe(0);
      expect(report.summary.passed).toBe(1);
    } finally {
      a.stop(true);
      b.stop(true);
    }
  });

  test("fails on a business value or an unexpected status", async () => {
    const a = serve(() => ({ amount: "100.0000" }));
    const b = serve(() => ({ amount: "99.0000" }), 500);
    const dir = tempDir();
    const file = writeFixture(dir, "edge.json", fixture([
      { name: "money", method: "GET", path: "/api/v1/x", expectStatus: [200] },
    ]));
    try {
      const report = await runReadReplay({
        a: `http://127.0.0.1:${a.port}`,
        b: `http://127.0.0.1:${b.port}`,
        fixtures: file,
        surface: "edge",
      });
      expect(report.summary.failed).toBe(1);
      expect(report.fixtures[0]!.cases[0]!.differences.length).toBeGreaterThan(0);
    } finally {
      a.stop(true);
      b.stop(true);
    }
  });
});
