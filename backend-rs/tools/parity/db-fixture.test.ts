import { afterAll, describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  DB_SMOKE_DIR,
  parsePlainDumpListing,
  verifyFixture,
  type DbFixtureManifest,
} from "./db-fixture";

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

describe("plain dump listing", () => {
  test("accepts INSERT and COPY data blocks", () => {
    const listing = parsePlainDumpListing(
      [
        "CREATE TABLE public.alpha (id integer);",
        "CREATE TABLE public.beta (id integer);",
        "CREATE VIEW public.gamma AS SELECT 1;",
        "COPY public.alpha (id) FROM stdin;",
        "INSERT INTO public.beta (id) VALUES (1);",
      ].join("\n"),
    );
    expect(listing).toEqual({ tableCount: 2, viewCount: 1, dataTables: ["alpha", "beta"] });
  });
});

describe("committed db-smoke fixture (P0-T11)", () => {
  test("the checksum and restore listing match the committed dump", () => {
    const fixture = verifyFixture(DB_SMOKE_DIR);
    expect(fixture.format).toBe("pg_dump-plain");
    expect(fixture.name).toBe("compact.sql");
    expect(fixture.bytes).toBeLessThan(5 * 1024 * 1024);
    expect(fixture.schemaVersion).toBe("46");
    expect(fixture.seededProfile).toBe("COMPACT-SLICE");
    expect(fixture.tableCount).toBeGreaterThan(150);
    expect(fixture.dataTables).toContain("merchants");
    expect(fixture.dataTables).toContain("payment_links");
    expect(fixture.dataTables).toContain("system_execution_plane");
  });

  test("a changed data table listing is rejected", () => {
    const dir = tempDir();
    const sql = [
      "CREATE TABLE public.one (id integer);",
      "CREATE VIEW public.v AS SELECT 1;",
      "INSERT INTO public.one VALUES (1);",
    ].join("\n");
    const bytes = Buffer.from(sql);
    fs.writeFileSync(path.join(dir, "compact.sql"), bytes);
    const fixture: DbFixtureManifest = {
      ...manifest(bytes),
      name: "compact.sql",
      format: "pg_dump-plain",
      tableCount: 1,
      viewCount: 1,
      dataTables: ["one"],
    };
    fs.writeFileSync(path.join(dir, "compact.json"), JSON.stringify(fixture, null, 2));
    expect(verifyFixture(dir).dataTables).toEqual(["one"]);

    fs.writeFileSync(
      path.join(dir, "compact.json"),
      JSON.stringify({ ...fixture, dataTables: ["other"] }, null, 2),
    );
    expect(() => verifyFixture(dir)).toThrow("PARITY_FIXTURE_TABLE_LIST_MISMATCH");
  });
});
