import { afterAll, describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { verifyFixture, type DbFixtureManifest } from "./db-fixture";

const tempDirs: string[] = [];

const tempDir = (): string => {
  const dir = fs.mkdtempSync(path.join(process.env.PARITY_TMP_DIR ?? os.tmpdir(), "pg-db-fixture-"));
  tempDirs.push(dir);
  return dir;
};

afterAll(() => {
  for (const dir of tempDirs) fs.rmSync(dir, { recursive: true, force: true });
});

const manifest = (bytes: Buffer): DbFixtureManifest => ({
  formatVersion: 2,
  name: "compact.dump",
  format: "pg_dump-custom",
  bytes: bytes.length,
  sha256: createHash("sha256").update(bytes).digest("hex"),
  createdAt: new Date(0).toISOString(),
  schemaVersion: "46",
  seededProfile: "COMPACT",
  migrations: 50,
  historySha256: "0".repeat(64),
  note: "test",
});

describe("db fixture manifest", () => {
  test("verifies a matching dump and rejects corruption", () => {
    const dir = tempDir();
    const bytes = Buffer.from("fake custom dump");
    fs.writeFileSync(path.join(dir, "compact.dump"), bytes);
    fs.writeFileSync(path.join(dir, "compact.json"), JSON.stringify(manifest(bytes), null, 2));

    const verified = verifyFixture(dir);
    expect(verified.sha256).toBe(manifest(bytes).sha256);

    fs.writeFileSync(path.join(dir, "compact.dump"), Buffer.from("fake custom dumP"));
    expect(() => verifyFixture(dir)).toThrow("PARITY_FIXTURE_CHECKSUM_MISMATCH");
  });

  test("fails on a missing manifest and a missing dump", () => {
    const empty = tempDir();
    expect(() => verifyFixture(empty)).toThrow("PARITY_FIXTURE_MANIFEST_MISSING");

    const dir = tempDir();
    const bytes = Buffer.from("dump");
    fs.writeFileSync(path.join(dir, "compact.json"), JSON.stringify(manifest(bytes), null, 2));
    expect(() => verifyFixture(dir)).toThrow("PARITY_FIXTURE_DUMP_MISSING");
  });
});
