/**
 * S-DB-01: the schema-version boot gate (TS half).
 *
 * `start()` calls `assertSchemaCompatible()` before the plane fence, the workers and the listener.
 * The release window is N-1: `[REQUIRED_SCHEMA_VERSION - 1, REQUIRED_SCHEMA_VERSION]`. The failure
 * is the exact line the Rust gate prints:
 *
 * ```text
 * SCHEMA_VERSION_INCOMPATIBLE have=45 need=[46,47]
 * ```
 *
 * A missing `schema_versions` table/row reports `have=missing`.
 */
import { REQUIRED_SCHEMA_VERSION } from "../../prisma/schemaVersion";
import { client } from "../../prisma/client";

export const REQUIRED_SCHEMA_MIN = REQUIRED_SCHEMA_VERSION - 1;
export const REQUIRED_SCHEMA_MAX = REQUIRED_SCHEMA_VERSION;

export class SchemaVersionIncompatibleError extends Error {
  readonly code = "SCHEMA_VERSION_INCOMPATIBLE";

  constructor(readonly have: number | null) {
    super(
      `SCHEMA_VERSION_INCOMPATIBLE have=${have ?? "missing"} need=[${REQUIRED_SCHEMA_MIN},${REQUIRED_SCHEMA_MAX}]`,
    );
    this.name = "SchemaVersionIncompatibleError";
  }
}

/** Pure decision: returns the version inside the window, throws the exact failure otherwise. */
export const checkSchemaVersion = (current: number | null): number => {
  if (
    current !== null
    && Number.isInteger(current)
    && current >= REQUIRED_SCHEMA_MIN
    && current <= REQUIRED_SCHEMA_MAX
  ) {
    return current;
  }
  throw new SchemaVersionIncompatibleError(current);
};

export interface SchemaVersionSource {
  $queryRaw<T = unknown>(query: TemplateStringsArray, ...values: unknown[]): Promise<T>;
}

const defaultSource = (): SchemaVersionSource => client as unknown as SchemaVersionSource;

/** Read `schema_versions.version` (`id = 1`), or `null` when the table/row is absent. */
export const readSchemaVersion = async (
  db: SchemaVersionSource = defaultSource(),
): Promise<number | null> => {
  const exists = await db.$queryRaw<Array<{ present: boolean }>>`
    SELECT to_regclass('schema_versions') IS NOT NULL AS present
  `;
  if (!exists[0]?.present) {
    return null;
  }
  const rows = await db.$queryRaw<Array<{ version: number | bigint }>>`
    SELECT version FROM schema_versions WHERE id = 1
  `;
  const version = rows[0]?.version;
  return version === undefined ? null : Number(version);
};

/** The boot gate. */
export const assertSchemaCompatible = async (
  db: SchemaVersionSource = defaultSource(),
): Promise<number> => checkSchemaVersion(await readSchemaVersion(db));
