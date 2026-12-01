/**
 * S-DB-06 / S-DB-09 database hardening migration and the S-DB-07/08/09 audits.
 *
 * The text assertions are DB-free: they run in the fast core suite and keep the
 * migration aligned with `prisma/schema.prisma`. When a test database is
 * reachable, the audit scripts are executed as-is inside their own
 * `BEGIN TRANSACTION READ ONLY`, which proves that PostgreSQL accepts them (a
 * real parse) without changing a row.
 */
import { describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { Client } from "pg";

const coreRoot = path.join(import.meta.dirname, "..");
const repositoryRoot = path.join(coreRoot, "..");
const coreMigrations = path.join(coreRoot, "prisma", "migrations");
const rustMigrations = path.join(repositoryRoot, "backend-rs", "db", "migrations");
const auditsDirectory = path.join(repositoryRoot, "backend-rs", "db", "audits");
const migrationName = "20261130140000_db_integrity_hardening";
const coreSqlPath = path.join(coreMigrations, migrationName, "migration.sql");
const rustSqlPath = path.join(rustMigrations, migrationName, "migration.sql");

const sql = fs.readFileSync(coreSqlPath, "utf8");
const executableSql = sql
  .split("\n")
  .filter((line) => !line.trimStart().startsWith("--"))
  .join("\n");

/** Remove comments and string literals so keyword checks do not read prose. */
const maskSql = (text: string): string => {
  let out = "";
  let index = 0;
  while (index < text.length) {
    const char = text[index]!;
    if (char === "-" && text[index + 1] === "-") {
      while (index < text.length && text[index] !== "\n") index += 1;
      continue;
    }
    if (char === "/" && text[index + 1] === "*") {
      index += 2;
      while (index < text.length && !(text[index] === "*" && text[index + 1] === "/")) index += 1;
      index += 2;
      continue;
    }
    if (char === "'") {
      out += "''";
      index += 1;
      while (index < text.length) {
        if (text[index] === "'" && text[index + 1] === "'") {
          index += 2;
          continue;
        }
        if (text[index] === "'") {
          index += 1;
          break;
        }
        index += 1;
      }
      continue;
    }
    out += char;
    index += 1;
  }
  return out;
};

const migrationDirectories = (): string[] =>
  fs
    .readdirSync(coreMigrations, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .filter((name) => /^\d{14}_[a-z0-9_]+$/.test(name))
    .sort();

const readMigration = (name: string): string =>
  fs.readFileSync(path.join(coreMigrations, name, "migration.sql"), "utf8");

const schemaModels = (): Array<{ model: string; table: string; body: string }> => {
  const schema = fs.readFileSync(path.join(coreRoot, "prisma", "schema.prisma"), "utf8");
  return [...schema.matchAll(/^model\s+(\w+)\s*\{([\s\S]*?)^\}/gm)].map((match) => {
    const model = match[1]!;
    const body = match[2]!;
    const mapped = /@@map\("([^"]+)"\)/.exec(body);
    return { model, table: mapped ? mapped[1]! : model, body };
  });
};

const APPEND_ONLY = new Set(["journal_entries", "journal_lines", "audit_log"]);

const triggerTables = (): string[] => {
  const start = sql.indexOf("FOREACH table_name IN ARRAY ARRAY[");
  expect(start).toBeGreaterThanOrEqual(0);
  const end = sql.indexOf("]", start);
  expect(end).toBeGreaterThan(start);
  return [...sql.slice(start, end).matchAll(/'([a-z0-9_]+)'/g)].map((match) => match[1]!);
};

const auditFiles = ["constraint-candidates.sql", "updated_at-null.sql", "index-usage.sql"] as const;
const auditSql = new Map<string, string>(
  auditFiles.map((file) => [file, fs.readFileSync(path.join(auditsDirectory, file), "utf8")]),
);

describe("S-DB-06/S-DB-09 migration", () => {
  test("is mirrored byte-for-byte into the Rust history", () => {
    expect(fs.existsSync(rustSqlPath)).toBe(true);
    expect(fs.readFileSync(rustSqlPath, "utf8")).toBe(sql);
  });

  test("is recorded in backend-rs/db/migrations.sha256 with the matching checksum", () => {
    const manifestPath = path.join(repositoryRoot, "backend-rs", "db", "migrations.sha256");
    const lines = fs
      .readFileSync(manifestPath, "utf8")
      .split("\n")
      .map((line) => line.trim())
      .filter(Boolean);
    const matching = lines.filter((line) => line.endsWith(`./${migrationName}/migration.sql`));
    expect(matching).toHaveLength(1);
    const expected = matching[0]!.split(/\s+/)[0]!;
    const actual = createHash("sha256").update(fs.readFileSync(rustSqlPath)).digest("hex");
    expect(actual).toBe(expected);
  });

  test("lists every Rust migration directory with its checksum", () => {
    const manifest = fs.readFileSync(path.join(repositoryRoot, "backend-rs", "db", "migrations.sha256"), "utf8");
    const entries = new Map(
      manifest
        .split("\n")
        .map((line) => line.trim())
        .filter((line) => line && !line.startsWith("#"))
        .map((line) => {
          const [hash, ...rest] = line.split(/\s+/);
          return [rest.join(" ").replace(/^\.\//, ""), hash] as const;
        }),
    );
    const directories = fs
      .readdirSync(rustMigrations, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map((entry) => entry.name);
    for (const directory of directories) {
      expect(entries.get(`${directory}/migration.sql`)).toBe(
        createHash("sha256")
          .update(fs.readFileSync(path.join(rustMigrations, directory, "migration.sql")))
          .digest("hex"),
      );
    }
  });

  test("adds the two BRIN indexes the schema supports and no duplicate", () => {
    // `notifications.created_at` and `inbound_events.received_at` are the two
    // retention scans that exist in the schema. `background_jobs.finished_at`
    // from the design is not a column (the worker writes completed_at and no
    // purge reads it), so it must not be indexed here.
    expect(executableSql).toContain('"notifications_created_at_brin_idx"');
    expect(executableSql).toContain('ON "notifications" USING brin ("created_at")');
    expect(executableSql).toContain('"inbound_events_received_at_brin_idx"');
    expect(executableSql).toContain('ON "inbound_events" USING brin ("received_at")');
    expect(executableSql).not.toMatch(/background_jobs[^\n]*brin/i);
    expect([...executableSql.matchAll(/USING brin/g)]).toHaveLength(2);
    expect([...executableSql.matchAll(/CREATE INDEX IF NOT EXISTS/g)]).toHaveLength(2);

    // No earlier migration already built a BRIN on these two tables.
    const others = migrationDirectories()
      .filter((name) => name !== migrationName)
      .map(readMigration)
      .join("\n");
    for (const table of ["notifications", "inbound_events"]) {
      expect(others).not.toMatch(new RegExp(`ON "${table}" USING brin`, "i"));
    }
  });

  test("defines the shared, type-aware touch function", () => {
    expect(sql).toContain("CREATE OR REPLACE FUNCTION pgw_touch_updated_at() RETURNS trigger");
    expect(sql).toContain(`pg_typeof(NEW."updated_at") = 'timestamp with time zone'::regtype`);
    expect(sql).toContain(`NEW."updated_at" := statement_timestamp();`);
    expect(sql).toContain(`NEW."updated_at" := statement_timestamp() AT TIME ZONE 'UTC';`);
    expect(sql).toContain("RETURN NEW;");
    // The design says now(); statement_timestamp() is the closer match to
    // Prisma's statement-time @updatedAt and is explained in the header.
    expect(sql).toContain("statement_timestamp()");
  });

  test("installs the trigger on exactly the mutable updated_at tables", () => {
    const tables = triggerTables();
    expect(new Set(tables).size).toBe(tables.length);
    expect(tables).toHaveLength(88);

    const expected = schemaModels()
      .filter((model) => /^\s*updatedAt\s/m.test(model.body))
      .map((model) => model.table)
      .filter((table) => !APPEND_ONLY.has(table))
      .sort();
    expect([...tables].sort()).toEqual(expected);

    for (const table of APPEND_ONLY) {
      expect(tables).not.toContain(table);
      expect(executableSql).not.toContain(table);
    }
    expect(sql).toContain("to_regclass(table_name)");
    expect(sql).toContain("relkind_now NOT IN ('r', 'p')");
    expect(sql).toContain("DROP TRIGGER IF EXISTS pgw_touch_updated_at ON %s");
    expect(sql).toContain("CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON %s");
  });

  test("sets the DEFAULT only when the column exists and is a timestamp", () => {
    expect(sql).toContain(`ALTER TABLE %s ALTER COLUMN "updated_at" SET DEFAULT now()`);
    expect(sql).toContain(`SET DEFAULT (now() AT TIME ZONE ''UTC'')`);
    expect(sql).toContain(`a.atttypid IN ('timestamp'::regtype, 'timestamptz'::regtype)`);
    expect(sql).toContain("IF column_type IS NULL THEN");
    expect(sql).toContain("IF NOT has_default THEN");
    expect(sql).toContain("a.atthasdef");
  });

  test("is idempotent and online-safe", () => {
    const firstStatement = sql
      .split("\n")
      .map((line) => line.trim())
      .find((line) => line.length > 0 && !line.startsWith("--"));
    expect(firstStatement).toBe("SET lock_timeout = '5s';");
    expect(executableSql).toContain("SET statement_timeout = '15min';");
    expect(executableSql).toContain("CREATE OR REPLACE FUNCTION");
    expect(executableSql).toContain("CREATE INDEX IF NOT EXISTS");
    expect(executableSql).toContain("DROP TRIGGER IF EXISTS");
    expect(executableSql).toContain("to_regclass");
    expect(executableSql).not.toMatch(/CREATE INDEX(?! IF NOT EXISTS)/);
  });

  test("does not bump the schema version or touch the append-only ledger and audit triggers", () => {
    const executable = maskSql(sql);
    expect(executable).not.toMatch(/schema_versions/i);
    for (const table of APPEND_ONLY) expect(executable).not.toContain(table);
    expect(executable).not.toMatch(/journal_entries|journal_lines|audit_log/i);
    expect(executable).not.toMatch(/pgw_reject_ledger_mutation|pgw_reject_audit_log_mutation/);
    expect(executable).not.toMatch(
      /pgw_journal_entries_append_only|pgw_journal_lines_append_only|pgw_audit_log_append_only/,
    );
  });
});

describe("database audits (S-DB-07/S-DB-08/S-DB-09)", () => {
  test("exist and are documented as read-only", () => {
    expect(fs.existsSync(path.join(auditsDirectory, "README.md"))).toBe(true);
    for (const file of auditFiles) {
      const text = auditSql.get(file)!;
      expect(text).toContain("read-only");
      expect(text).toContain("BEGIN TRANSACTION READ ONLY;");
      expect(text.trimEnd().endsWith("COMMIT;")).toBe(true);
      expect(text).not.toContain("pg_sleep");
      expect(text).not.toContain("$$");
    }
  });

  test("contain only read-only SQL", () => {
    for (const file of auditFiles) {
      const masked = maskSql(auditSql.get(file)!);
      expect(masked).not.toMatch(
        /\b(INSERT|UPDATE|DELETE|MERGE|ALTER|TRUNCATE|GRANT|REVOKE|COPY|VACUUM|REINDEX|CLUSTER|REFRESH|CALL|CREATE|DROP)\b/i,
      );
      let depth = 0;
      let balanced = true;
      for (const char of masked) {
        if (char === "(") depth += 1;
        if (char === ")") depth -= 1;
        if (depth < 0) balanced = false;
      }
      expect(balanced).toBe(true);
      expect(depth).toBe(0);
    }
  });

  test("constraint-candidates covers every FK and CHECK candidate from the design", () => {
    const text = auditSql.get("constraint-candidates.sql")!;
    for (const needle of [
      "payment_attempts.wallet_id",
      "wallet_gl_account_id",
      "reconciliation_items.gateway_id",
      "reconciliation_items.operator_case_id",
      "gl_shard_repairs.actor_id",
      "gl_shard_repairs.approval_request_id",
      "pg_input_is_valid",
      "total_charged_amount = requested_amount + surcharge_amount",
      "currency::text !~ '^[A-Z]{3}$'",
      "shard_seq",
      "journal_lines_shard_seq_positive",
      "fk-blockers",
    ]) {
      expect(text).toContain(needle);
    }
  });

  test("updated_at-null covers triggers, defaults, types, nulls and created_at", () => {
    const text = auditSql.get("updated_at-null.sql")!;
    for (const needle of [
      "pgw_touch_updated_at",
      "query_to_xml",
      '"updated_at" IS NULL',
      '"updated_at" > now() + interval',
      '"updated_at" < "created_at"',
      "missing-default",
      "missing-trigger",
      "wrong-type",
      "journal_entries",
      "journal_lines",
      "audit_log",
      "schema_versions",
      "is_system_table",
    ]) {
      expect(text).toContain(needle);
    }
  });

  test("index-usage covers the S-DB-08 evidence", () => {
    const text = auditSql.get("index-usage.sql")!;
    for (const needle of [
      "pg_stat_database",
      "pg_stat_user_indexes",
      "idx_scan = 0",
      "stats_reset",
      "payment_attempts",
      "background_jobs",
      "indnkeyatts",
      "index-prefix",
      "fillfactor",
      "reclaimable",
    ]) {
      expect(text).toContain(needle);
    }
  });
});

// The audit scripts scan whole tables, so they are executed only on request
// (`PGW_RUN_DB_AUDITS=1`) and only against a reachable, current test database.
// The manual run is documented in backend-rs/db/audits/README.md.
const databaseUrl = process.env.POSTGRES_TEST_DATABASE_URL ?? process.env.DATABASE_URL ?? "";
const runAuditExecution = process.env.PGW_RUN_DB_AUDITS === "1";
const auditDatabaseReady = await (async (): Promise<boolean> => {
  try {
    if (!runAuditExecution || !databaseUrl) return false;
    if (!/test/i.test(new URL(databaseUrl).pathname.replace(/^\//, ""))) return false;
    const probe = new Client({ connectionString: databaseUrl, connectionTimeoutMillis: 1_000 });
    await probe.connect();
    const result = await probe.query(`
      SELECT to_regclass('payment_attempts') IS NOT NULL
         AND to_regclass('gl_shard_repairs') IS NOT NULL
         AND to_regclass('backup_catalog_runs') IS NOT NULL
         AND EXISTS (
           SELECT 1 FROM information_schema.columns
           WHERE table_name = 'payment_attempts' AND column_name = 'wallet_gl_account_id'
         )
         AND EXISTS (
           SELECT 1 FROM information_schema.columns
           WHERE table_name = 'payment_attempts' AND column_name = 'canonical_error'
         ) AS present`);
    await probe.end();
    return result.rows[0]?.present === true;
  } catch {
    return false;
  }
})();

describe.skipIf(!auditDatabaseReady)("database audits execute read-only", () => {
  for (const file of auditFiles) {
    test(file, async () => {
      const client = new Client({ connectionString: databaseUrl });
      await client.connect();
      try {
        // The file owns BEGIN READ ONLY ... COMMIT; a real parse plus execution
        // against the migrated test database, with every write refused.
        await client.query(auditSql.get(file)!);
      } finally {
        await client.end().catch(() => undefined);
      }
    });
  }
});
