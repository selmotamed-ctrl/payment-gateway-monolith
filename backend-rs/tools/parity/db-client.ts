/**
 * Minimal Bun SQL access for the parity tools, shared by the identity lookup and the journey
 * snapshots. `Bun.SQL` is the same driver `db-diff.ts` uses; no `pg` dependency is introduced.
 */

export interface SqlRunner {
  query: <T = Record<string, unknown>>(sql: string, params?: unknown[]) => Promise<T[]>;
  close: () => Promise<void>;
}

const bunSql = (): unknown => (globalThis as { Bun?: { SQL?: unknown } }).Bun?.SQL;

const withUtc = (url: string): string => {
  try {
    const parsed = new URL(url);
    if (!parsed.searchParams.has("options")) {
      parsed.searchParams.set("options", "-c timezone=UTC");
    }
    return parsed.toString();
  } catch {
    return url;
  }
};

export const connectSql = (url: string): SqlRunner => {
  const SQL = bunSql();
  if (typeof SQL !== "function") {
    throw new Error(
      "PG_DRIVER_MISSING: this Bun runtime has no built-in SQL client (Bun.SQL); use Bun >= 1.2",
    );
  }
  const sql = new (SQL as new (
    url: string,
    options?: Record<string, unknown>,
  ) => {
    unsafe: (query: string, values?: unknown[]) => Promise<Record<string, unknown>[]>;
    close: () => Promise<void>;
  })(withUtc(url), { max: 2 });
  return {
    query: async <T = Record<string, unknown>>(query: string, params?: unknown[]) =>
      (await sql.unsafe(query, params)) as T[],
    close: () => sql.close(),
  };
};

/** A JSONB column may arrive as an object or as text depending on the driver mode. */
export const parseJsonArray = (value: unknown): string[] => {
  const raw =
    typeof value === "string"
      ? (() => {
          try {
            return JSON.parse(value) as unknown;
          } catch {
            return [];
          }
        })()
      : value;
  if (Array.isArray(raw)) return raw.map(String);
  if (raw !== null && typeof raw === "object") {
    const record = raw as Record<string, unknown>;
    const groups = record.groups;
    if (Array.isArray(groups)) {
      return groups.flatMap((entry) => (Array.isArray(entry) ? entry.map(String) : [String(entry)]));
    }
  }
  return [];
};
