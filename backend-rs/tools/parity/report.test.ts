import { describe, expect, test } from "bun:test";
import { buildParityReport, checkCutover, routeCounts, type RouteStatusFile } from "./report";
import type { ReadReplayReport } from "./read-replay";
import type { WriteReplayReport } from "./write-replay";
import type { DbDiffReport } from "./db-diff";

const read = (failed: number): ReadReplayReport => ({
  mode: "read-replay",
  surface: "edge",
  pair: { a: "http://ts", b: "http://rs", labelA: "ts", labelB: "rs", tls: false },
  fixtures: [],
  summary: { fixtures: 1, cases: 2, passed: 2 - failed, failed, differences: failed },
});

const write = (failed: number, dbFailed: number): WriteReplayReport => ({
  mode: "write-replay",
  scenario: "checkout",
  surface: "core",
  pair: { a: "http://ts", b: "http://rs", labelA: "ts", labelB: "rs", tls: false },
  steps: [],
  summary: {
    steps: 2,
    passed: 2 - failed,
    failed,
    differences: failed,
    dbFailed,
    dbChecked: true,
  },
});

const db = (diff: number): DbDiffReport => ({
  databases: { a: "a", b: "b" },
  tables: [],
  exact: [],
  summary: {
    tables: 3,
    equal: 3 - diff,
    diff,
    skipped: 0,
    exactChecks: 3,
    exactFailed: 0,
  },
});

const routes: RouteStatusFile = {
  version: 1,
  statuses: {
    "checkout-back GET /api/v1/pay/:linkKey": "live-rs",
    "checkout-back POST /api/v1/pay/:linkKey/initiate": "live-rs",
    "merchant-back GET /api/v1/merchant/payments": "todo",
  },
};

describe("parity report", () => {
  test("missing evidence is INCOMPLETE, never PASS", () => {
    const report = buildParityReport({});
    expect(report.verdict).toBe("INCOMPLETE");
    expect(report.cutoverReady).toBe(false);
    expect(report.summary.evidenceSources).toBe(0);
  });

  test("all four green sources pass and are cutover ready", () => {
    const report = buildParityReport({
      read: read(0),
      write: write(0, 0),
      db: db(0),
      migrate: { upToDate: true, schemaCompatible: true, pending: [], failed: [] },
      routes,
    });
    expect(report.verdict).toBe("PASS");
    expect(report.cutoverReady).toBe(true);
    expect(report.routes).toEqual({
      total: 3,
      liveRs: 2,
      ported: 0,
      scaffold: 0,
      deferred: 0,
      todo: 1,
    });
  });

  test("one failing source fails the report", () => {
    const report = buildParityReport({
      read: read(0),
      write: write(1, 0),
      db: db(0),
      migrate: { upToDate: true },
    });
    expect(report.verdict).toBe("FAIL");
    expect(report.summary.failed).toBe(1);
  });

  test("route counts and the cutover gate", () => {
    expect(routeCounts(routes)?.liveRs).toBe(2);
    const report = buildParityReport({
      read: read(0),
      write: write(0, 0),
      db: db(0),
      migrate: { upToDate: true },
      routes,
    });
    expect(checkCutover(report, routes, "checkout").ready).toBe(true);
    expect(checkCutover(report, routes, "merchant").ready).toBe(false);
    expect(checkCutover(report, routes, "nothing").ready).toBe(false);
  });
});
