/**
 * P0-T11 database fixture: a synthetic database dump with a checksum and a restore command.
 *
 * Two formats share one manifest shape and one fixture directory convention:
 *
 * - `pg_dump-custom` `db/compact.dump` — the full COMPACT seed. A CI artefact, not committed.
 * - `pg_dump-plain` `db-smoke/compact.sql` — the small committed schema-46 image plus a
 *   COMPACT-shaped reference slice (`tests/parity-fixtures/db-smoke`). CI can restore it without a
 *   seeder, and `verify` checks its schema/table listing from the SQL text alone.
 *
 * Commands:
 *   bun backend-rs/tools/parity/db-fixture.ts dump         # DATABASE_URL -> db/compact.dump
 *   bun backend-rs/tools/parity/db-fixture.ts dump-plain   # DATABASE_URL -> db-smoke/compact.sql
 *   bun backend-rs/tools/parity/db-fixture.ts adopt        # manifest for an existing dump
 *   bun backend-rs/tools/parity/db-fixture.ts verify       # checksum + manifest (+ listing)
 *   bun backend-rs/tools/parity/db-fixture.ts status       # what is on disk
 *   bun backend-rs/tools/parity/db-fixture.ts restore --yes        # DATABASE_URL_B <- fixture
 *   bun backend-rs/tools/parity/db-fixture.ts prepare --yes        # A and B <- fixture
 *
 * The restore is destructive for a custom dump (`--clean --if-exists`) and needs an empty database
 * for a plain dump. It refuses to run without `--yes`. `pg_dump`/`pg_restore`/`psql` are system
 * tools; `PG_BIN_DIR` can point at a PostgreSQL 18 bin directory when they are not on PATH.
 *
 * CI without Bun: `tools/parity/db-fixture.sh` implements the same manifest and commands (including
 * `dump-plain` and `smoke`) with `pg_dump`, `pg_restore`, `psql` and `sha256sum`.
 */

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(HERE, "../../..");
export const DB_FIXTURE_DIR = path.join(REPO_ROOT, "backend-rs", "tests", "parity-fixtures", "db");
export const DB_SMOKE_DIR = path.join(REPO_ROOT, "backend-rs", "tests", "parity-fixtures", "db-smoke");
export const DUMP_NAME = "compact.dump";
export const SMOKE_DUMP_NAME = "compact.sql";
export const MANIFEST_NAME = "compact.json";
export const FIXTURE_FORMAT_VERSION = 2;

/** `pg_dump-custom` is the bulk COMPACT artefact; `pg_dump-plain` is the committed smoke image. */
export type FixtureFormat = "pg_dump-custom" | "pg_dump-plain";

export interface DbFixtureManifest {
  formatVersion: number;
  name: string;
  format: FixtureFormat;
  bytes: number;
  sha256: string;
  createdAt: string;
  schemaVersion: string | null;
  requiredSchemaVersion?: string | null;
  seededProfile: string;
  /** Marker set when the fixture was seeded (for example the seeder completion key). */
  seedMarker?: string | null;
  pgDumpVersion?: string | null;
  /** Number of migration directories shipped with the fixture build. */
  migrations?: number;
  /** SHA-256 of `backend-rs/db/migrations.sha256`, binding the fixture to a history. */
  historySha256?: string | null;
  /** Plain dumps only: `CREATE TABLE` count and the data-bearing table names (restore listing). */
  tableCount?: number;
  viewCount?: number;
  dataTables?: string[];
  note: string;
}

/** Listing derived from a plain `pg_dump` file without a database. */
export interface PlainDumpListing {
  tableCount: number;
  viewCount: number;
  dataTables: string[];
}

const plainRowsPattern = /^(?:INSERT INTO|COPY) public\.([a-z0-9_]+)/gm;
const createTablePattern = /^CREATE TABLE /gm;
const createViewPattern = /^CREATE (?:OR REPLACE )?(?:MATERIALIZED )?VIEW /gm;

const countMatches = (text: string, pattern: RegExp): number => {
  let count = 0;
  const matches = text.matchAll(pattern);
  while (!matches.next().done) count += 1;
  return count;
};

/** Parse the restore listing of a plain dump: schema table/view counts and the data table set. */
export const parsePlainDumpListing = (sql: string): PlainDumpListing => {
  const dataTables = new Set<string>();
  for (const match of sql.matchAll(plainRowsPattern)) {
    dataTables.add(match[1]!);
  }
  return {
    tableCount: countMatches(sql, createTablePattern),
    viewCount: countMatches(sql, createViewPattern),
    dataTables: [...dataTables].sort(),
  };
};

const tool = (name: string): string => {
  const binDir = process.env.PG_BIN_DIR;
  if (binDir) {
    const candidate = path.join(binDir, name);
    if (fs.existsSync(candidate)) return candidate;
  }
  return name;
};

const redact = (url: string): string => {
  try {
    const parsed = new URL(url);
    if (parsed.password) parsed.password = "***";
    return parsed.toString();
  } catch {
    return "<invalid url>";
  }
};

const run = (
  command: string[],
  capture = false,
  env?: Record<string, string | undefined>,
): string => {
  const result = spawnSync(command[0]!, command.slice(1), {
    stdio: capture ? ["ignore", "pipe", "pipe"] : "inherit",
    encoding: "utf8",
    ...(env ? { env } : {}),
  });
  if (result.error) throw new Error(`${command[0]} failed: ${result.error.message}`);
  if (result.status !== 0) {
    const detail = capture ? (result.stderr ?? "").trim() : "";
    throw new Error(`${command[0]} exited with ${result.status}${detail ? `: ${detail}` : ""}`);
  }
  return capture ? (result.stdout ?? "").trim() : "";
};

const sha256File = (file: string): string => {
  const hash = createHash("sha256");
  hash.update(fs.readFileSync(file));
  return hash.digest("hex");
};

const historyInfo = (): { migrations: number; historySha256: string | null } => {
  const dir = path.join(REPO_ROOT, "backend-rs", "db", "migrations");
  let migrations = 0;
  try {
    migrations = fs
      .readdirSync(dir, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .filter((entry) => fs.existsSync(path.join(dir, entry.name, "migration.sql")))
      .length;
  } catch {
    migrations = 0;
  }
  const manifest = path.join(REPO_ROOT, "backend-rs", "db", "migrations.sha256");
  return {
    migrations,
    historySha256: fs.existsSync(manifest) ? sha256File(manifest) : null,
  };
};

const queryScalar = (url: string, sql: string): string | null => {
  try {
    const output = run(
      [
        tool("psql"),
        "--no-psqlrc",
        "-At",
        "-v",
        "ON_ERROR_STOP=1",
        `--dbname=${url}`,
        "-c",
        sql,
      ],
      true,
    );
    const value = output.split("\n")[0]?.trim();
    return value && value.length > 0 ? value : null;
  } catch {
    return null;
  }
};

const readManifest = (dir: string): DbFixtureManifest | null => {
  const file = path.join(dir, MANIFEST_NAME);
  if (!fs.existsSync(file)) return null;
  return JSON.parse(fs.readFileSync(file, "utf8")) as DbFixtureManifest;
};

interface BuildManifestOptions {
  name: string;
  format: FixtureFormat;
  createdAt?: string;
}

const buildManifest = (
  dir: string,
  sourceUrl: string | undefined,
  options: BuildManifestOptions,
): DbFixtureManifest => {
  const target = path.join(dir, options.name);
  if (!fs.existsSync(target)) {
    throw new Error(`PARITY_FIXTURE_DUMP_MISSING: ${target} does not exist`);
  }
  const history = historyInfo();
  const manifest: DbFixtureManifest = {
    formatVersion: FIXTURE_FORMAT_VERSION,
    name: options.name,
    format: options.format,
    bytes: fs.statSync(target).size,
    sha256: sha256File(target),
    createdAt: options.createdAt ?? new Date().toISOString(),
    schemaVersion: sourceUrl
      ? queryScalar(sourceUrl, "select max(version)::text from schema_versions")
      : null,
    requiredSchemaVersion: sourceUrl
      ? queryScalar(sourceUrl, "select version::text from schema_versions order by updated_at desc limit 1")
      : null,
    seededProfile: process.env.SYNTHETIC_SEED_PROFILE ?? "COMPACT",
    seedMarker: process.env.PARITY_SEED_MARKER ?? null,
    pgDumpVersion: (() => {
      try {
        return run([tool("pg_dump"), "--version"], true);
      } catch {
        return null;
      }
    })(),
    migrations: history.migrations,
    historySha256: history.historySha256,
    note:
      options.format === "pg_dump-plain"
        ? "Restore into a fresh database with `db-fixture.sh smoke-restore --yes` (or psql -v ON_ERROR_STOP=1 -f). The full COMPACT seed stays in db/compact.dump."
        : "Restore with db-fixture.ts prepare --yes (or db-fixture.sh prepare --yes); compare with db-diff.ts.",
  };
  if (options.format === "pg_dump-plain") {
    const listing = parsePlainDumpListing(fs.readFileSync(target, "utf8"));
    manifest.tableCount = listing.tableCount;
    manifest.viewCount = listing.viewCount;
    manifest.dataTables = listing.dataTables;
  }
  return manifest;
};

const writeManifest = (dir: string, manifest: DbFixtureManifest): void => {
  fs.writeFileSync(path.join(dir, MANIFEST_NAME), `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
};

export interface FixtureRestoreOptions {
  /** Verify the dump before restoring (default true). */
  verify?: boolean;
  /** Pass `--single-transaction` to pg_restore. */
  singleTransaction?: boolean;
}

/**
 * Verify the fixture and restore it into `targetUrl`. Exported for `write-replay --restore-fixture`.
 * The caller owns the destructive confirmation. A plain dump needs an empty database; a custom
 * dump is restored with `--clean --if-exists`.
 */
export const restoreFixture = (targetUrl: string, dir: string, options: FixtureRestoreOptions = {}): void => {
  const absolute = path.resolve(dir);
  const manifest = options.verify === false ? readManifest(absolute) : verifyFixture(absolute);
  if (!manifest) {
    throw new Error(`PARITY_FIXTURE_MANIFEST_MISSING: no ${MANIFEST_NAME} in ${absolute}`);
  }
  const source = path.join(absolute, manifest.name);
  console.log(`Restoring ${source} -> ${redact(targetUrl)}`);
  if (manifest.format === "pg_dump-plain") {
    run([
      tool("psql"),
      "--no-psqlrc",
      "-v",
      "ON_ERROR_STOP=1",
      "--single-transaction",
      `--dbname=${targetUrl}`,
      `--file=${source}`,
    ]);
    return;
  }
  run([
    tool("pg_restore"),
    "--clean",
    "--if-exists",
    "--no-owner",
    "--no-privileges",
    "--exit-on-error",
    ...(options.singleTransaction ? ["--single-transaction"] : []),
    `--dbname=${targetUrl}`,
    source,
  ]);
};

export interface VerifyResult {
  manifest: DbFixtureManifest;
  checksumOk: boolean;
}

/**
 * Verify the manifest and checksum. Throws with a stable error code on any mismatch. A plain dump
 * additionally has its restore listing (table/view counts and data tables) checked against the
 * manifest, so the committed ceiling/contents cannot drift silently.
 */
export const verifyFixture = (dir: string): DbFixtureManifest => {
  const manifest = readManifest(dir);
  if (!manifest) throw new Error(`PARITY_FIXTURE_MANIFEST_MISSING: no ${MANIFEST_NAME} in ${dir}; run \`dump\` or \`adopt\` first`);
  if (manifest.formatVersion < 1) {
    throw new Error(`PARITY_FIXTURE_FORMAT_UNSUPPORTED: ${manifest.formatVersion}`);
  }
  if (manifest.format !== "pg_dump-custom" && manifest.format !== "pg_dump-plain") {
    throw new Error(`PARITY_FIXTURE_FORMAT_INVALID: ${String(manifest.format)}`);
  }
  const target = path.join(dir, manifest.name);
  if (!fs.existsSync(target)) {
    throw new Error(`PARITY_FIXTURE_DUMP_MISSING: manifest names ${manifest.name} but the file is missing`);
  }
  const bytes = fs.statSync(target).size;
  const sha256 = sha256File(target);
  if (bytes !== manifest.bytes) {
    throw new Error(`PARITY_FIXTURE_SIZE_MISMATCH: manifest ${manifest.bytes}, file ${bytes}`);
  }
  if (sha256 !== manifest.sha256) {
    throw new Error(`PARITY_FIXTURE_CHECKSUM_MISMATCH: manifest ${manifest.sha256}, file ${sha256}`);
  }
  if (manifest.format === "pg_dump-plain") {
    const listing = parsePlainDumpListing(fs.readFileSync(target, "utf8"));
    if (manifest.tableCount !== undefined && manifest.tableCount !== listing.tableCount) {
      throw new Error(
        `PARITY_FIXTURE_TABLE_COUNT_MISMATCH: manifest ${manifest.tableCount}, dump ${listing.tableCount}`,
      );
    }
    if (manifest.viewCount !== undefined && manifest.viewCount !== listing.viewCount) {
      throw new Error(
        `PARITY_FIXTURE_VIEW_COUNT_MISMATCH: manifest ${manifest.viewCount}, dump ${listing.viewCount}`,
      );
    }
    if (manifest.dataTables !== undefined) {
      const expected = [...manifest.dataTables].sort();
      if (expected.join(",") !== listing.dataTables.join(",")) {
        throw new Error(
          `PARITY_FIXTURE_TABLE_LIST_MISMATCH: manifest [${expected.join(",")}], dump [${listing.dataTables.join(",")}]`,
        );
      }
    }
  }
  return manifest;
};

const dump = (dir: string): void => {
  const url = process.env.DATABASE_URL;
  if (!url) throw new Error("DATABASE_URL is required for `dump` (a COMPACT-seeded TS database)");
  fs.mkdirSync(dir, { recursive: true });
  const target = path.join(dir, DUMP_NAME);
  console.log(`Dumping ${redact(url)} -> ${target}`);
  run([
    tool("pg_dump"),
    "--format=custom",
    "--compress=9",
    "--no-owner",
    "--no-privileges",
    `--file=${target}`,
    url,
  ]);
  const manifest = buildManifest(dir, url, { name: DUMP_NAME, format: "pg_dump-custom" });
  writeManifest(dir, manifest);
  console.log(
    `Wrote ${MANIFEST_NAME}: ${manifest.bytes} bytes, sha256 ${manifest.sha256}, ` +
      `schema ${manifest.schemaVersion ?? "unknown"}, ${manifest.migrations ?? 0} migrations`,
  );
};

/** Lines the plain dump adds per run (random psql guard token) or per pg_dump release. */
const stripVolatilePlainLines = (text: string): string =>
  text
    .split("\n")
    .filter(
      (line) =>
        !line.startsWith("\\restrict ") &&
        !line.startsWith("\\unrestrict ") &&
        !line.startsWith("-- Dumped from database version") &&
        !line.startsWith("-- Dumped by pg_dump version"),
    )
    .join("\n");

const dumpPlain = (dir: string): void => {
  const url = process.env.DATABASE_URL;
  if (!url) throw new Error("DATABASE_URL is required for `dump-plain` (a migrated smoke database)");
  fs.mkdirSync(dir, { recursive: true });
  const target = path.join(dir, SMOKE_DUMP_NAME);
  const scratch = `${target}.tmp`;
  console.log(`Dumping ${redact(url)} -> ${target}`);
  run(
    [
      tool("pg_dump"),
      "--format=plain",
      "--no-owner",
      "--no-privileges",
      "--inserts",
      `--file=${scratch}`,
      url,
    ],
    false,
    { ...process.env, PGTZ: "UTC" },
  );
  fs.writeFileSync(target, stripVolatilePlainLines(fs.readFileSync(scratch, "utf8")), "utf8");
  fs.rmSync(scratch, { force: true });
  const manifest = buildManifest(dir, url, { name: SMOKE_DUMP_NAME, format: "pg_dump-plain" });
  writeManifest(dir, manifest);
  console.log(
    `Wrote ${MANIFEST_NAME}: ${manifest.bytes} bytes, sha256 ${manifest.sha256}, ` +
      `${manifest.tableCount ?? 0} tables, ${manifest.dataTables?.length ?? 0} data tables`,
  );
};

const adopt = (dir: string): void => {
  const plain =
    fs.existsSync(path.join(dir, SMOKE_DUMP_NAME)) && !fs.existsSync(path.join(dir, DUMP_NAME));
  const manifest = buildManifest(dir, process.env.DATABASE_URL, {
    name: plain ? SMOKE_DUMP_NAME : DUMP_NAME,
    format: plain ? "pg_dump-plain" : "pg_dump-custom",
  });
  writeManifest(dir, manifest);
  console.log(
    `Adopted ${manifest.name}: ${manifest.bytes} bytes, sha256 ${manifest.sha256}`,
  );
};

const status = (dir: string, json: boolean): void => {
  const manifest = readManifest(dir);
  if (json) {
    console.log(JSON.stringify({ dir, manifest }, null, 2));
    return;
  }
  if (!manifest) {
    console.log(`No fixture in ${dir}. Run \`dump\` or \`adopt\`.`);
    return;
  }
  const target = path.join(dir, manifest.name);
  const present = fs.existsSync(target);
  const bytes = present ? fs.statSync(target).size : 0;
  console.log(`fixture: ${manifest.name} (${manifest.format})`);
  console.log(`present: ${present} (${bytes} bytes)`);
  console.log(`sha256:  ${manifest.sha256}`);
  console.log(`schema:  ${manifest.schemaVersion ?? "unknown"}`);
  console.log(`created: ${manifest.createdAt}`);
  console.log(`profile: ${manifest.seededProfile}`);
  if (manifest.tableCount !== undefined) console.log(`tables:  ${manifest.tableCount}`);
  if (manifest.dataTables !== undefined) console.log(`data:    ${manifest.dataTables.length} tables`);
  if (present && bytes !== manifest.bytes) console.log("WARNING: file size differs from the manifest");
};

const fixtureDir = (): string =>
  process.env.PARITY_DB_FIXTURE_DIR
    ? path.resolve(process.env.PARITY_DB_FIXTURE_DIR)
    : DB_FIXTURE_DIR;

const smokeDir = (): string =>
  process.env.PARITY_DB_FIXTURE_DIR
    ? path.resolve(process.env.PARITY_DB_FIXTURE_DIR)
    : DB_SMOKE_DIR;

const HELP = `Usage: bun backend-rs/tools/parity/db-fixture.ts <command> [options]

Commands:
  dump                 pg_dump DATABASE_URL into tests/parity-fixtures/db/compact.dump + manifest
  dump-plain           pg_dump DATABASE_URL into the small db-smoke/compact.sql + manifest
  adopt                Write the manifest for an existing dump (custom or plain)
  verify [--strict]    Recompute the checksum, compare the manifest and restore listing
  status [--json]      Show the fixture and manifest state
  smoke                Verify the committed db-smoke fixture (no database, no environment)
  smoke-status         Show the committed db-smoke manifest
  smoke-restore --yes  psql the db-smoke fixture into DATABASE_URL_B (empty database)
  restore --yes        Restore the fixture into DATABASE_URL_B (destructive for a custom dump)
  prepare --yes        Restore the fixture into DATABASE_URL_A and DATABASE_URL_B (destructive)

Environment:
  DATABASE_URL         Source (TS) database for dump/dump-plain; also used for the schema version.
  DATABASE_URL_A       First target for prepare.
  DATABASE_URL_B       Target for restore/prepare/smoke-restore.
  SYNTHETIC_SEED_PROFILE  Recorded in the manifest (default COMPACT).
  PARITY_SEED_MARKER   Optional marker recorded in the manifest.
  PARITY_DB_FIXTURE_DIR  Override the fixture directory.
  PG_BIN_DIR           Directory holding pg_dump/pg_restore/psql when they are not on PATH.

The full COMPACT dump is not committed; store it as a CI artefact together with compact.json.
The db-smoke/compact.sql image is committed and is what smoke verifies.
For CI images without Bun use tools/parity/db-fixture.sh, which reads the same manifest.
`;

const isMain = (): boolean => {
  const entry = process.argv[1];
  if (!entry) return false;
  try {
    return fs.realpathSync(path.resolve(entry)) === fs.realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
};

const printVerified = (manifest: DbFixtureManifest): void => {
  console.log(
    `OK ${manifest.name}: ${manifest.bytes} bytes, sha256 ${manifest.sha256}, ` +
      `schema ${manifest.schemaVersion ?? "unknown"}`,
  );
  if (manifest.tableCount !== undefined) {
    console.log(
      `   listing: ${manifest.tableCount} tables, ${manifest.viewCount ?? 0} views, ` +
        `${manifest.dataTables?.length ?? 0} data tables`,
    );
  }
};

const main = (): number => {
  const argv = process.argv.slice(2);
  const command = argv[0];
  const dir = fixtureDir();
  const smoke = smokeDir();
  try {
    switch (command) {
      case "dump":
        dump(dir);
        return 0;
      case "dump-plain":
        dumpPlain(smoke);
        return 0;
      case "adopt":
        adopt(dir);
        return 0;
      case "verify": {
        const manifest = verifyFixture(dir);
        if (argv.includes("--strict") && manifest.format === "pg_dump-custom") {
          run([tool("pg_restore"), "--list", path.join(dir, manifest.name)], true);
        }
        printVerified(manifest);
        return 0;
      }
      case "status":
        status(dir, argv.includes("--json"));
        return 0;
      case "smoke": {
        printVerified(verifyFixture(smoke));
        return 0;
      }
      case "smoke-status":
        status(smoke, argv.includes("--json"));
        return 0;
      case "smoke-restore": {
        if (!argv.includes("--yes")) {
          throw new Error("refusing a destructive smoke-restore without --yes (use an empty database)");
        }
        const url = process.env.DATABASE_URL_B;
        if (!url) throw new Error("DATABASE_URL_B is required for `smoke-restore`");
        verifyFixture(smoke);
        restoreFixture(url, smoke);
        console.log("Restored the db-smoke fixture. Next: run the read/write smoke replay.");
        return 0;
      }
      case "restore": {
        if (!argv.includes("--yes")) {
          throw new Error("refusing a destructive restore without --yes (it drops and recreates objects)");
        }
        const url = process.env.DATABASE_URL_B;
        if (!url) throw new Error("DATABASE_URL_B is required for `restore` (the Rust-side parity database)");
        restoreFixture(url, dir);
        console.log("Restore complete. Next: run the scenario, then `db-diff.ts` or `write-replay.ts`.");
        return 0;
      }
      case "prepare": {
        if (!argv.includes("--yes")) {
          throw new Error("refusing a destructive prepare without --yes (it drops and recreates objects)");
        }
        const a = process.env.DATABASE_URL_A;
        const b = process.env.DATABASE_URL_B;
        if (!a || !b) {
          throw new Error("DATABASE_URL_A and DATABASE_URL_B are required for `prepare`");
        }
        verifyFixture(dir);
        restoreFixture(a, dir, { verify: false });
        restoreFixture(b, dir, { verify: false });
        console.log("Prepared both parity databases from the fixture.");
        return 0;
      }
      case "--help":
      case "-h":
        console.log(HELP);
        return 0;
      case undefined:
        console.log(HELP);
        return 2;
      default:
        console.error(`unknown command ${command}`);
        console.error(HELP);
        return 2;
    }
  } catch (error) {
    console.error((error as Error).message);
    return 2;
  }
};

if (isMain()) {
  process.exitCode = main();
}
