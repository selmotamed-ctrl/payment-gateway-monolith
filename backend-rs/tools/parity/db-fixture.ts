/**
 * P0-T11 database fixture: a COMPACT synthetic seed dump with a checksum and a restore command,
 * stored under `backend-rs/tests/parity-fixtures/db/`.
 *
 * The dump is a CI artefact, not a committed binary: it is produced once from a database populated
 * with the TS synthetic seeder (`SYNTHETIC_SEED_PROFILE=COMPACT`), verified with a SHA-256 sidecar,
 * and restored into the two dual-DB parity databases before a write replay.
 *
 * Commands:
 *   bun backend-rs/tools/parity/db-fixture.ts dump       # DATABASE_URL -> fixture dir
 *   bun backend-rs/tools/parity/db-fixture.ts adopt      # manifest for an existing dump
 *   bun backend-rs/tools/parity/db-fixture.ts verify     # checksum + manifest (+ optional pg_restore list)
 *   bun backend-rs/tools/parity/db-fixture.ts status     # what is on disk
 *   bun backend-rs/tools/parity/db-fixture.ts restore --yes            # DATABASE_URL_B <- dump
 *   bun backend-rs/tools/parity/db-fixture.ts prepare --yes           # A and B <- dump
 *
 * The restore is destructive (`--clean --if-exists`). It refuses to run without `--yes`.
 * `pg_dump` and `pg_restore` are system tools; `PG_BIN_DIR` can point at a PostgreSQL 18 bin
 * directory when they are not on PATH. The SHA-256 is computed in-process.
 *
 * CI without Bun: `tools/parity/db-fixture.sh` implements the same manifest and commands with
 * `pg_dump`, `pg_restore`, `psql` and `sha256sum`. The two implementations read the same JSON.
 */

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(HERE, "../../..");
export const DB_FIXTURE_DIR = path.join(REPO_ROOT, "backend-rs", "tests", "parity-fixtures", "db");
export const DUMP_NAME = "compact.dump";
export const MANIFEST_NAME = "compact.json";
export const FIXTURE_FORMAT_VERSION = 2;

export interface DbFixtureManifest {
  formatVersion: number;
  name: string;
  format: "pg_dump-custom";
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
  note: string;
}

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

const run = (command: string[], capture = false): string => {
  const result = spawnSync(command[0]!, command.slice(1), {
    stdio: capture ? ["ignore", "pipe", "pipe"] : "inherit",
    encoding: "utf8",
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

const buildManifest = (dir: string, sourceUrl: string | undefined, createdAt?: string): DbFixtureManifest => {
  const target = path.join(dir, DUMP_NAME);
  if (!fs.existsSync(target)) {
    throw new Error(`PARITY_FIXTURE_DUMP_MISSING: ${target} does not exist`);
  }
  const history = historyInfo();
  return {
    formatVersion: FIXTURE_FORMAT_VERSION,
    name: DUMP_NAME,
    format: "pg_dump-custom",
    bytes: fs.statSync(target).size,
    sha256: sha256File(target),
    createdAt: createdAt ?? new Date().toISOString(),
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
    note: "Restore with db-fixture.ts prepare --yes (or db-fixture.sh prepare --yes); compare with db-diff.ts.",
  };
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
 * The caller owns the destructive confirmation.
 */
export const restoreFixture = (targetUrl: string, dir: string, options: FixtureRestoreOptions = {}): void => {
  const absolute = path.resolve(dir);
  const manifest = options.verify === false ? readManifest(absolute) : verifyFixture(absolute);
  if (!manifest) {
    throw new Error(`PARITY_FIXTURE_MANIFEST_MISSING: no ${MANIFEST_NAME} in ${absolute}`);
  }
  const source = path.join(absolute, manifest.name);
  console.log(`Restoring ${source} -> ${redact(targetUrl)} (clean)`);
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
 * Verify the manifest and checksum. Throws with a stable error code on any mismatch.
 */
export const verifyFixture = (dir: string): DbFixtureManifest => {
  const manifest = readManifest(dir);
  if (!manifest) throw new Error(`PARITY_FIXTURE_MANIFEST_MISSING: no ${MANIFEST_NAME} in ${dir}; run \`dump\` or \`adopt\` first`);
  if (manifest.formatVersion < 1) {
    throw new Error(`PARITY_FIXTURE_FORMAT_UNSUPPORTED: ${manifest.formatVersion}`);
  }
  if (manifest.format !== "pg_dump-custom") {
    throw new Error(`PARITY_FIXTURE_FORMAT_INVALID: ${manifest.format}`);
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
  const manifest = buildManifest(dir, url);
  writeManifest(dir, manifest);
  console.log(
    `Wrote ${MANIFEST_NAME}: ${manifest.bytes} bytes, sha256 ${manifest.sha256}, ` +
      `schema ${manifest.schemaVersion ?? "unknown"}, ${manifest.migrations ?? 0} migrations`,
  );
};

const adopt = (dir: string): void => {
  const manifest = buildManifest(dir, process.env.DATABASE_URL, undefined);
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
  console.log(`fixture: ${manifest.name}`);
  console.log(`present: ${present} (${bytes} bytes)`);
  console.log(`sha256:  ${manifest.sha256}`);
  console.log(`schema:  ${manifest.schemaVersion ?? "unknown"}`);
  console.log(`created: ${manifest.createdAt}`);
  console.log(`profile: ${manifest.seededProfile}`);
  if (present && bytes !== manifest.bytes) console.log("WARNING: file size differs from the manifest");
};

const fixtureDir = (): string =>
  process.env.PARITY_DB_FIXTURE_DIR
    ? path.resolve(process.env.PARITY_DB_FIXTURE_DIR)
    : DB_FIXTURE_DIR;

const HELP = `Usage: bun backend-rs/tools/parity/db-fixture.ts <command> [options]

Commands:
  dump                 pg_dump DATABASE_URL into tests/parity-fixtures/db/compact.dump + manifest
  adopt                Write the manifest for an existing compact.dump (no dump)
  verify [--strict]    Recompute the checksum, compare the manifest, optionally run pg_restore --list
  status [--json]      Show the fixture and manifest state
  restore --yes        pg_restore the fixture into DATABASE_URL_B (destructive)
  prepare --yes        pg_restore the fixture into DATABASE_URL_A and DATABASE_URL_B (destructive)

Environment:
  DATABASE_URL         Source (TS) database for dump; also used for the schema version.
  DATABASE_URL_A       First target for prepare.
  DATABASE_URL_B       Target for restore/prepare.
  SYNTHETIC_SEED_PROFILE  Recorded in the manifest (default COMPACT).
  PARITY_SEED_MARKER   Optional marker recorded in the manifest.
  PARITY_DB_FIXTURE_DIR  Override the fixture directory.
  PG_BIN_DIR           Directory holding pg_dump/pg_restore/psql when they are not on PATH.

The dump is not committed; store it as a CI artefact together with compact.json.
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

const main = (): number => {
  const argv = process.argv.slice(2);
  const command = argv[0];
  const dir = fixtureDir();
  try {
    switch (command) {
      case "dump":
        dump(dir);
        return 0;
      case "adopt":
        adopt(dir);
        return 0;
      case "verify": {
        const manifest = verifyFixture(dir);
        if (argv.includes("--strict")) {
          run([tool("pg_restore"), "--list", path.join(dir, manifest.name)], true);
        }
        console.log(
          `OK ${manifest.name}: ${manifest.bytes} bytes, sha256 ${manifest.sha256}, ` +
            `schema ${manifest.schemaVersion ?? "unknown"}`,
        );
        return 0;
      }
      case "status":
        status(dir, argv.includes("--json"));
        return 0;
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
