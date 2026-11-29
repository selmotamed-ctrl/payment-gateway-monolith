import { describe, expect, test } from "bun:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  assertDistinctDatabases,
  assertReadOnlyMethod,
  databaseIdentity,
  parseJsonBody,
  redactUrl,
  sameDatabase,
} from "./http-client";

describe("parity HTTP guards", () => {
  test("read replay accepts GET/HEAD only", () => {
    expect(() => assertReadOnlyMethod("get")).not.toThrow();
    expect(() => assertReadOnlyMethod("HEAD")).not.toThrow();
    expect(() => assertReadOnlyMethod("POST")).toThrow("PARITY_READ_ONLY_VIOLATION");
  });

  test("database identity ignores credentials, TLS and startup options", () => {
    const a = "postgresql://user:secret@db.example:5432/parity_a?sslmode=no-verify&options=-c%20timezone%3DUTC";
    const b = "postgres://other@DB.EXAMPLE:5432/parity_a";
    expect(databaseIdentity(a)).toBe("db.example:5432/parity_a");
    expect(sameDatabase(a, b)).toBe(true);
    expect(redactUrl(a)).not.toContain("secret");
  });

  test("distinct database guard refuses the source and the same database", () => {
    expect(() =>
      assertDistinctDatabases({
        a: "postgresql://u@h/a",
        b: "postgresql://u@h/b",
        source: "postgresql://u@h/source",
      }),
    ).not.toThrow();
    expect(() =>
      assertDistinctDatabases({ a: "postgresql://u@h/a", b: "postgresql://u@h/a" }),
    ).toThrow("PARITY_DATABASE_SAME");
    expect(() =>
      assertDistinctDatabases({
        a: "postgresql://u@h/source",
        b: "postgresql://u@h/b",
        source: "postgresql://u@h/source",
      }),
    ).toThrow("PARITY_SOURCE_DATABASE_REFUSED");
  });

  test("parses JSON bodies and keeps plain text", () => {
    const json = {
      status: 200,
      headers: {},
      body: Buffer.from('{"ok":true}'),
      bodyText: '{"ok":true}',
    };
    expect(parseJsonBody(json)).toEqual({ ok: true });
    expect(
      parseJsonBody({ status: 200, headers: {}, body: Buffer.from("up"), bodyText: "up" }),
    ).toBe("up");
  });

  test("loadTlsMaterial fails when only half of the client pair is supplied", async () => {
    const { loadTlsMaterial } = await import("./http-client");
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pg-tls-"));
    const ca = path.join(dir, "ca.crt");
    const cert = path.join(dir, "client.crt");
    fs.writeFileSync(ca, "ca");
    fs.writeFileSync(cert, "cert");
    try {
      expect(() => loadTlsMaterial({ ca })).not.toThrow();
      expect(() => loadTlsMaterial({ cert })).toThrow("PARITY_TLS_INCOMPLETE");
      expect(() => loadTlsMaterial({ ca: path.join(dir, "missing") })).toThrow(
        "PARITY_TLS_CA_UNREADABLE",
      );
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});
