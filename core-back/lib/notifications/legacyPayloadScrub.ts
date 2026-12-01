/**
 * S-SEC-11: one-off scrub of legacy plaintext MFA/invitation secrets.
 *
 * Before the `mfa_challenges` change (2026-11-04) an SMS code or a staff
 * invitation token was stored directly in `notifications.payload_json.code` /
 * `.token`. The current writer stores a Vault-sealed `codeCiphertext` /
 * `tokenCiphertext` instead, but rows written earlier still carry the plaintext
 * value. This helper removes it in bounded batches; a row that is still QUEUED
 * is suppressed rather than delivered with its secret removed (a code from
 * before the migration is stale and its value is not recoverable afterwards).
 *
 * The housekeeping worker scrubs the sealed `*Ciphertext` keys of finished
 * notifications continuously; this is the one-time pass for the plaintext
 * generation only. Run it with `bun run notifications:scrub-legacy`.
 */
export interface LegacyNotificationScrubDb {
  $queryRawUnsafe<T = unknown>(sql: string, ...params: unknown[]): Promise<T>;
}

export interface LegacyNotificationScrubOptions {
  /** Rows per statement (default 500, max 5000). */
  batchSize?: number;
  /** Statements per run (default 200). A short batch ends the run. */
  maxBatches?: number;
  /** Timestamp written to `updated_at` (default now). */
  now?: Date;
}

export interface LegacyNotificationScrubResult {
  /** Rows whose plaintext `code` / `token` was removed. */
  scrubbed: number;
  /** QUEUED rows that were suppressed instead of delivered without their secret. */
  suppressed: number;
  /** Rows still carrying a plaintext key when the run stopped (0 = clean). */
  remaining: number;
}

const clamp = (value: number | undefined, fallback: number, min: number, max: number): number => {
  const parsed = Number.isFinite(value) ? Number(value) : fallback;
  return Math.min(max, Math.max(min, Math.floor(parsed)));
};

export const scrubLegacyNotificationSecrets = async (
  db: LegacyNotificationScrubDb,
  options: LegacyNotificationScrubOptions = {},
): Promise<LegacyNotificationScrubResult> => {
  const batchSize = clamp(options.batchSize, 500, 1, 5_000);
  const maxBatches = clamp(options.maxBatches, 200, 1, 10_000);
  const now = options.now ?? new Date();
  let scrubbed = 0;
  let suppressed = 0;

  for (let batch = 0; batch < maxBatches; batch += 1) {
    // One statement per batch: the sub-select locks the rows it picks (SKIP LOCKED
    // keeps a concurrent housekeeping tick moving) and the UPDATE is atomic.
    // RETURNING yields the post-update status, so the suppressed count is exact.
    const rows = await db.$queryRawUnsafe<Array<{ status: string }>>(
      `WITH target AS (
         SELECT id FROM notifications
         WHERE payload_json ? 'code' OR payload_json ? 'token'
         ORDER BY created_at ASC
         LIMIT $2
         FOR UPDATE SKIP LOCKED
       )
       UPDATE notifications n
       SET payload_json = n.payload_json - 'code' - 'token',
           status = CASE WHEN n.status = 'QUEUED' THEN 'SUPPRESSED'::"NotificationStatus" ELSE n.status END,
           updated_at = $1
       FROM target t
       WHERE n.id = t.id
       RETURNING n.status`,
      now,
      batchSize,
    );
    const changed = rows.length;
    if (changed === 0) break;
    scrubbed += changed;
    suppressed += rows.filter((row) => row.status === "SUPPRESSED").length;
    if (changed < batchSize) break;
  }

  const remaining = Number(
    (
      await db.$queryRawUnsafe<Array<{ n: string }>>(
        `SELECT count(*)::text AS n FROM notifications WHERE payload_json ? 'code' OR payload_json ? 'token'`,
      )
    )[0]?.n ?? 0,
  );

  return { scrubbed, suppressed, remaining };
};
