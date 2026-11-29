import { describe, expect, test } from "bun:test";
import {
  configuredLogLevel,
  normaliseLogLevel,
  requestLogLevel,
  shouldLog,
} from "../../lib/security/logLevel";
import {
  accessLogDbStats,
  recordDbQueries,
  storageTelemetry,
} from "../../lib/storageEngine/telemetry";

describe("S-OPS-04 LOG_LEVEL is honoured", () => {
  test("known levels and the safe fallback", () => {
    expect(normaliseLogLevel("debug")).toBe("debug");
    expect(normaliseLogLevel("WARN")).toBe("warn");
    expect(normaliseLogLevel("error")).toBe("error");
    expect(normaliseLogLevel("verbose")).toBe("info");
    expect(normaliseLogLevel(undefined)).toBe("info");
  });

  test("a configured level suppresses the quieter lines", () => {
    expect(shouldLog("info", "debug")).toBe(false);
    expect(shouldLog("info", "info")).toBe(true);
    expect(shouldLog("error", "warn")).toBe(false);
    expect(shouldLog("error", "error")).toBe(true);
    expect(shouldLog("debug", "info")).toBe(true);
  });

  test("a finished request is classified like the console channel", () => {
    expect(requestLogLevel(200, false, false)).toBe("info");
    expect(requestLogLevel(404, false, false)).toBe("warn");
    expect(requestLogLevel(500, false, false)).toBe("error");
    expect(requestLogLevel(200, true, false)).toBe("error");
  });

  test("the process value is read from LOG_LEVEL", () => {
    const previous = process.env.LOG_LEVEL;
    process.env.LOG_LEVEL = "warn";
    expect(configuredLogLevel()).toBe("warn");
    if (previous === undefined) {
      delete process.env.LOG_LEVEL;
    } else {
      process.env.LOG_LEVEL = previous;
    }
  });
});

describe("S-OPS-01 access-log counters", () => {
  test("SQL work is counted per request context", () => {
    expect(accessLogDbStats()).toEqual({ dbQueries: 0, dbDurationMs: 0 });
    storageTelemetry.run({}, () => {
      recordDbQueries(1, 2.4);
      recordDbQueries(2, 3.1);
      expect(accessLogDbStats()).toEqual({ dbQueries: 3, dbDurationMs: 6 });
      // Outside a context (or with a non-positive count) nothing changes.
      recordDbQueries(0, 100);
      expect(accessLogDbStats().dbQueries).toBe(3);
    });
    expect(accessLogDbStats()).toEqual({ dbQueries: 0, dbDurationMs: 0 });
  });
});
