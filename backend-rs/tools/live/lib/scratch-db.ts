/**
 * Scratch database lifecycle for the dual-database replay.
 *
 * Two modes:
 * - caller-supplied URLs (`--a-db`/`--b-db`) are used as-is; the harness never drops them;
 * - `--template <postgres-url>` creates two fresh databases from `template0` on the same server
 *   (same credentials/TLS parameters), stamps the Sandbox execution plane at the database level
 *   and drops them at the end unless `--keep-db` is set.
 *
 * The Sandbox plane is selected deliberately: the money journeys use Fake Rails and the only
 * refund endpoint that exists in both implementations is the Sandbox one
 * (`POST /internal/sandbox/merchant/payments/:attemptId/refund`). `ALTER DATABASE ... SET
 * app.execution_plane` must run before migrations because the v38 migration inserts the single
 * `system_execution_plane` row from that setting.
 */

import { assertDistinctDatabases, databaseIdentity } from "./http-client";
import { isSafeDatabaseName } from "./command";
import { redactUrl } from "./redact";

export interface DatabasePair {
  a: string;
  b: string;
  created: boolean;
  names: { a: string; b: string };
  adminUrl?: string;
}

export interface ScratchDatabaseOptions {
  /** Connection template; only used to derive credentials/host for `CREATE DATABASE`. */
  template: string;
  /** Prefix for the generated names; sanitised to `[a-z0-9_]`. */
  name?: string;
  /** Fixed timestamp suffix, mostly for a reproducible local run. */
  stamp?: string;
}

interface SqlClient {
  unsafe: (query: string, values?: unknown[]) => Promise<Record<string, unknown>[]>;
  close: () => Promise<void>;
}

const bunSql = (): unknown => (globalThis as { Bun?: { SQL?: unknown } }).Bun?.SQL;

const connect = (url: string): SqlClient => {
  const SQL = bunSql();
  if (typeof SQL !== "function") {
    throw new Error(
      "PG_DRIVER_MISSING: the dual-database replay needs Bun's built-in SQL client (Bun >= 1.2)",
    );
  }
  const sql = new (SQL as new (
    url: string,
    options?: Record<string, unknown>,
  ) => {
    unsafe: (query: string, values?: unknown[]) => Promise<Record<string, unknown>[]>;
    close: () => Promise<void>;
  })(url, { max: 1 });
  return { unsafe: (query, values) => sql.unsafe(query, values), close: () => sql.close() };
};

const quoteIdent = (name: string): string => `"${name.replaceAll('"', '""')}"`;

/** The database name encoded in a PostgreSQL URL. */
export const databaseNameFromUrl = (url: string): string => {
  const parsed = new URL(url);
  const raw = decodeURIComponent(parsed.pathname.replace(/^\/+/, ""));
  if (raw.length === 0) throw new Error("PARITY_DATABASE_URL_INVALID: the URL has no database name");
  return raw;
};

/** The maintenance connection: same host/credentials/TLS, database `postgres`. */
export const adminDatabaseUrl = (template: string): string => {
  const parsed = new URL(template);
  if (parsed.protocol !== "postgresql:" && parsed.protocol !== "postgres:") {
    throw new Error(
      `PARITY_DATABASE_URL_INVALID: expected postgresql://, got ${parsed.protocol}`,
    );
  }
  parsed.pathname = "/postgres";
  return parsed.toString();
};

/** Sanitise a user-supplied name prefix into a safe identifier. */
export const sanitizeScratchPrefix = (value: string | undefined): string => {
  const cleaned = (value ?? "pg_parity")
    .toLowerCase()
    .replace(/[^a-z0-9_]+/g, "_")
    .replace(/^_+|_+$/g, "");
  const withPrefix = cleaned.startsWith("pg_parity") ? cleaned : `pg_parity_${cleaned || "run"}`;
  return withPrefix.slice(0, 40);
};

/** `pg_parity_<stamp>_a` / `_b`, kept under PostgreSQL's 63-byte identifier limit. */
export const scratchDatabaseNames = (
  prefix: string,
  stamp: string,
): { a: string; b: string } => {
  const safePrefix = sanitizeScratchPrefix(prefix);
  const safeStamp = stamp.toLowerCase().replace(/[^a-z0-9]+/g, "").slice(0, 20) || "run";
  const base = `${safePrefix}_${safeStamp}`.slice(0, 58);
  const a = `${base}_a`;
  const b = `${base}_b`;
  if (!isSafeDatabaseName(a) || !isSafeDatabaseName(b)) {
    throw new Error(`PARITY_DATABASE_NAME_INVALID: generated name ${a}/${b}`);
  }
  return { a, b };
};

/** The URL of a database on the same server as the template. */
export const scratchDatabaseUrl = (template: string, name: string): string => {
  if (!isSafeDatabaseName(name)) {
    throw new Error(`PARITY_DATABASE_NAME_INVALID: ${name}`);
  }
  const parsed = new URL(template);
  parsed.pathname = `/${name}`;
  return parsed.toString();
};

/**
 * Stamp the Sandbox plane at the database level. This survives every future connection, including
 * the Rust migrator and the Prisma CLI, and is what makes the v38 migration insert `SANDBOX`.
 */
export const stampSandboxPlane = async (sql: SqlClient, name: string): Promise<void> => {
  const quoted = quoteIdent(name);
  await sql.unsafe(`ALTER DATABASE ${quoted} SET app.execution_plane = 'SANDBOX'`);
  await sql.unsafe(`ALTER DATABASE ${quoted} SET app.plane_fence_strict = 'true'`);
  await sql.unsafe(`ALTER DATABASE ${quoted} SET app.allow_fake_rails = 'true'`);
};

export interface PlaneRow {
  plane: string;
  allow_fake_rails: boolean;
}

/** Read the single `system_execution_plane` row (after migrations). */
export const readExecutionPlane = async (databaseUrl: string): Promise<PlaneRow | null> => {
  const sql = connect(databaseUrl);
  try {
    const rows = await sql.unsafe(
      `SELECT plane, allow_fake_rails FROM system_execution_plane WHERE id = 1`,
    );
    const row = rows[0];
    if (!row) return null;
    return {
      plane: String(row.plane),
      allow_fake_rails: row.allow_fake_rails === true,
    };
  } catch {
    return null;
  } finally {
    await sql.close();
  }
};

/**
 * Create two empty databases on the template server and stamp the Sandbox plane. On a partial
 * failure the created database is removed again.
 */
export const createScratchDatabases = async (
  options: ScratchDatabaseOptions,
): Promise<DatabasePair> => {
  const template = options.template;
  const adminUrl = adminDatabaseUrl(template);
  const stamp = options.stamp ?? new Date().toISOString().replace(/[-:.TZ]/g, "").slice(0, 14);
  const names = scratchDatabaseNames(options.name ?? "pg_parity", stamp);
  const a = scratchDatabaseUrl(template, names.a);
  const b = scratchDatabaseUrl(template, names.b);
  assertDistinctDatabases({ a, b });

  const sql = connect(adminUrl);
  const created: string[] = [];
  try {
    for (const name of [names.a, names.b]) {
      await sql.unsafe(
        `CREATE DATABASE ${quoteIdent(name)} TEMPLATE template0 ENCODING 'UTF8'`,
      );
      created.push(name);
      await stampSandboxPlane(sql, name);
    }
  } catch (error) {
    for (const name of created.reverse()) {
      try {
        await sql.unsafe(`DROP DATABASE IF EXISTS ${quoteIdent(name)} WITH (FORCE)`);
      } catch {
        // Best effort.
      }
    }
    await sql.close();
    throw new Error(
      `PARITY_DATABASE_CREATE_FAILED: ${(error as Error).message} (admin ${redactUrl(adminUrl)})`,
    );
  }
  await sql.close();

  return { a, b, created: true, names, adminUrl };
};

/** Validate a caller-supplied pair (never creates or drops anything). */
export const acceptDatabasePair = (a: string, b: string): DatabasePair => {
  assertDistinctDatabases({ a, b });
  return {
    a,
    b,
    created: false,
    names: {
      a: databaseNameFromUrl(a),
      b: databaseNameFromUrl(b),
    },
  };
};

/** Drop the two scratch databases; refuses when the pair was caller-supplied. */
export const dropScratchDatabases = async (pair: DatabasePair): Promise<void> => {
  if (!pair.created || !pair.adminUrl) return;
  const sql = connect(pair.adminUrl);
  try {
    for (const name of [pair.names.a, pair.names.b]) {
      if (!isSafeDatabaseName(name)) continue;
      await sql.unsafe(
        `SELECT pg_terminate_backend(pid) FROM pg_stat_activity
          WHERE datname = $1 AND pid <> pg_backend_pid()`,
        [name],
      );
      await sql.unsafe(`DROP DATABASE IF EXISTS ${quoteIdent(name)} WITH (FORCE)`);
    }
  } finally {
    await sql.close();
  }
};

/** Redacted identity for reports. */
export const describeDatabasePair = (pair: DatabasePair): Record<string, unknown> => ({
  a: redactUrl(pair.a),
  b: redactUrl(pair.b),
  created: pair.created,
  names: pair.names,
  identity: {
    a: databaseIdentity(pair.a),
    b: databaseIdentity(pair.b),
  },
});
