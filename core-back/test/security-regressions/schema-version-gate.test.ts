import { describe, expect, test } from "bun:test";
import { Pool } from "pg";
import {
  assertSchemaCompatible,
  checkSchemaVersion,
  REQUIRED_SCHEMA_MAX,
  REQUIRED_SCHEMA_MIN,
  SchemaVersionIncompatibleError,
  type SchemaVersionSource,
} from "../../lib/security/schemaVersion";

const codeOf = (fn: () => unknown): string | undefined => {
  try {
    fn();
  } catch (error) {
    return (error as { code?: string }).code;
  }
  return undefined;
};

describe("S-DB-01 schema version boot gate", () => {
  test("the release window is N-1", () => {
    expect(REQUIRED_SCHEMA_MAX - REQUIRED_SCHEMA_MIN).toBe(1);
  });

  test("versions inside the window pass", () => {
    expect(checkSchemaVersion(REQUIRED_SCHEMA_MIN)).toBe(REQUIRED_SCHEMA_MIN);
    expect(checkSchemaVersion(REQUIRED_SCHEMA_MAX)).toBe(REQUIRED_SCHEMA_MAX);
  });

  test("older, newer and missing versions fail with the exact line", () => {
    const older = new SchemaVersionIncompatibleError(REQUIRED_SCHEMA_MIN - 1);
    expect(older.message).toBe(
      `SCHEMA_VERSION_INCOMPATIBLE have=${REQUIRED_SCHEMA_MIN - 1} need=[${REQUIRED_SCHEMA_MIN},${REQUIRED_SCHEMA_MAX}]`,
    );
    expect(older.code).toBe("SCHEMA_VERSION_INCOMPATIBLE");
    expect(codeOf(() => checkSchemaVersion(REQUIRED_SCHEMA_MAX + 1))).toBe("SCHEMA_VERSION_INCOMPATIBLE");
    expect(new SchemaVersionIncompatibleError(null).message).toContain("have=missing");
    expect(() => checkSchemaVersion(Number.NaN)).toThrow();
  });

  test("a scan above the window refuses the process before startup", async () => {
    const source: SchemaVersionSource = {
      $queryRaw: (async (strings: TemplateStringsArray) => {
        const sql = strings.join("");
        if (sql.includes("to_regclass")) return [{ present: true }];
        return [{ version: REQUIRED_SCHEMA_MAX + 1 }];
      }) as SchemaVersionSource["$queryRaw"],
    };
    await expect(assertSchemaCompatible(source)).rejects.toThrow(/SCHEMA_VERSION_INCOMPATIBLE/);
  });

  test("a missing table reports missing", async () => {
    const source: SchemaVersionSource = {
      $queryRaw: (async () => [{ present: false }]) as SchemaVersionSource["$queryRaw"],
    };
    await expect(assertSchemaCompatible(source)).rejects.toThrow(
      `SCHEMA_VERSION_INCOMPATIBLE have=missing need=[${REQUIRED_SCHEMA_MIN},${REQUIRED_SCHEMA_MAX}]`,
    );
  });

  // DB-gated: uses the standard throwaway PostgreSQL and prints SKIP when unreachable.
  test("the live database passes the gate", async () => {
    const connectionString = process.env.DATABASE_URL
      ?? "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";
    const pool = new Pool({ connectionString, connectionTimeoutMillis: 1_500 });
    try {
      await pool.query("SELECT 1");
    } catch (error) {
      console.log(`SKIP: database is unreachable (${error instanceof Error ? error.message : String(error)})`);
      await pool.end().catch(() => undefined);
      return;
    }
    const source: SchemaVersionSource = {
      $queryRaw: (async (strings: TemplateStringsArray) =>
        (await pool.query(strings.join(""))).rows) as SchemaVersionSource["$queryRaw"],
    };
    try {
      const version = await assertSchemaCompatible(source);
      expect(version).toBeGreaterThanOrEqual(REQUIRED_SCHEMA_MIN);
    } finally {
      await pool.end();
    }
  });
});
