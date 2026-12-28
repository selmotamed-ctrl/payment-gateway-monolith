export const SHARDS_PER_PAGE = 10;

export function shardPage<T>(rows: readonly T[], requested: number) {
    const page = Math.max(1, Math.min(requested, Math.ceil(rows.length / SHARDS_PER_PAGE)));
    const start = (page - 1) * SHARDS_PER_PAGE;
    return { page, rows: rows.slice(start, start + SHARDS_PER_PAGE) };
}
