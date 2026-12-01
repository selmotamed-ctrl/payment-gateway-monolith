/**
 * S-SEC-11: run the one-time scrub of legacy plaintext MFA/invitation codes in
 * `notifications.payload_json` (see `lib/notifications/legacyPayloadScrub.ts`).
 *
 * Safe to re-run: a clean database reports `remaining: 0` and changes nothing.
 * A still-QUEUED legacy notification is SUPPRESSED, never delivered without its
 * secret. Run after the migration that introduced sealed codes:
 *   bun run notifications:scrub-legacy
 */
import { client } from "../prisma/client";
import { scrubLegacyNotificationSecrets } from "../lib/notifications/legacyPayloadScrub";

const batchSize = Number(process.env.NOTIFICATION_SCRUB_BATCH_SIZE ?? 500);
const maxBatches = Number(process.env.NOTIFICATION_SCRUB_MAX_BATCHES ?? 200);

const result = await scrubLegacyNotificationSecrets(client as never, {
  batchSize: Number.isFinite(batchSize) ? batchSize : 500,
  maxBatches: Number.isFinite(maxBatches) ? maxBatches : 200,
  now: new Date(),
});

console.log(
  `Legacy notification secret scrub: ${result.scrubbed} row(s) cleaned, `
  + `${result.suppressed} queued notification(s) suppressed, ${result.remaining} remaining.`,
);

if (result.remaining > 0) {
  console.error(
    "Plaintext code/token keys remain (the batch limit was reached). "
    + "Re-run the command or raise NOTIFICATION_SCRUB_MAX_BATCHES.",
  );
  process.exit(1);
}
