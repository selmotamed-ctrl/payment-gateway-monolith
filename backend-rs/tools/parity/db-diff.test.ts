import { describe, expect, test } from "bun:test";
import { applyKeyOverrides, isTimestampColumn, parseKeyOverrides } from "./db-diff";

describe("db-diff key rules", () => {
  test("parses repeated table=columns overrides", () => {
    expect(parseKeyOverrides("payment_attempts=link_id,idempotency_key")).toEqual({
      table: "payment_attempts",
      columns: ["link_id", "idempotency_key"],
    });
    expect(() => parseKeyOverrides("payment_attempts")).toThrow("--keys expects");
    expect(() => parseKeyOverrides("payment_attempts=")).toThrow("--keys expects");
  });

  test("merges overrides without dropping existing rules", () => {
    const merged = applyKeyOverrides(
      {
        ignoreColumns: ["id"],
        tables: { wallet: { ignoreColumns: ["merchant_id"], note: "wallet" } },
      },
      [{ table: "wallet", columns: ["currency"] }],
    );
    expect(merged.ignoreColumns).toEqual(["id"]);
    expect(merged.tables?.wallet).toEqual({
      ignoreColumns: ["merchant_id"],
      note: "wallet",
      keys: ["currency"],
    });
  });

  test("treats clock columns as volatile", () => {
    expect(isTimestampColumn("created_at")).toBe(true);
    expect(isTimestampColumn("updatedAt")).toBe(true);
    expect(isTimestampColumn("timestamp")).toBe(true);
    expect(isTimestampColumn("amount")).toBe(false);
  });
});
