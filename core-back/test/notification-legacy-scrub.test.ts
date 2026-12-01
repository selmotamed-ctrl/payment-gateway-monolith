/**
 * S-SEC-11: the one-time scrub of plaintext `code` / `token` keys left in
 * `notifications.payload_json` by the pre-`mfa_challenges` writer. Real
 * PostgreSQL 18 test database (skipped when unreachable).
 */
import { afterAll, describe, expect, test } from "bun:test";
import { randomUUID } from "node:crypto";
import { client } from "../prisma/client";
import { createPrisma, databaseIsReachable } from "./storage-engine/helpers/db";
import { scrubLegacyNotificationSecrets } from "../lib/notifications/legacyPayloadScrub";

const db = createPrisma({ max: 4 });
const describeDb = databaseIsReachable ? describe : describe.skip;
const created: string[] = [];
const RUN = randomUUID().slice(0, 8);

const notification = async (payload: Record<string, unknown>, status: "SENT" | "QUEUED" | "DELIVERED") => {
  const row = await client.notification.create({
    data: {
      eventId: `legacy-scrub-${RUN}-${randomUUID()}`,
      templateCode: "LOGIN_MFA",
      channel: "SMS",
      lang: "EN",
      payloadJson: payload as never,
      addressMasked: "*******1234",
      addressCiphertext: "sealed-address",
      status: status as never,
    },
  });
  created.push(row.id);
  return row.id;
};

afterAll(async () => {
  if (databaseIsReachable) {
    await client.$executeRawUnsafe(`DELETE FROM notifications WHERE id = ANY($1::uuid[])`, created);
  }
  await db.$disconnect();
  await client.$disconnect();
});

describeDb("legacy plaintext notification secrets (S-SEC-11)", () => {
  test("plaintext code/token keys are removed; a queued legacy notification is suppressed; sealed keys stay", async () => {
    const sent = await notification({ code: "123456", codeCiphertext: "sealed-code", other: 1 }, "SENT");
    const queued = await notification({ token: "plain-invite-token", subject: "invite" }, "QUEUED");
    const delivered = await notification({ subject: "no secret here" }, "DELIVERED");

    const result = await scrubLegacyNotificationSecrets(db as never, { batchSize: 100, now: new Date() });
    expect(result.scrubbed).toBeGreaterThanOrEqual(2);
    expect(result.suppressed).toBeGreaterThanOrEqual(1);

    const payload = async (id: string) => (await client.notification.findUniqueOrThrow({ where: { id } })).payloadJson;
    expect(await payload(sent)).toEqual({ codeCiphertext: "sealed-code", other: 1 });
    expect(await payload(queued)).toEqual({ subject: "invite" });
    expect((await client.notification.findUniqueOrThrow({ where: { id: queued } })).status).toBe("SUPPRESSED");
    expect(await payload(delivered)).toEqual({ subject: "no secret here" });

    const leftForThisSuite = async (): Promise<number> =>
      Number(
        (
          await client.$queryRawUnsafe<Array<{ n: string }>>(
            `SELECT count(*)::text AS n FROM notifications
             WHERE id = ANY($1::uuid[]) AND (payload_json ? 'code' OR payload_json ? 'token')`,
            created,
          )
        )[0]?.n ?? 0,
      );
    expect(await leftForThisSuite()).toBe(0);

    // A second pass leaves the cleaned rows alone (the suite's own rows stay clean).
    await scrubLegacyNotificationSecrets(db as never, { batchSize: 100, now: new Date() });
    expect(await leftForThisSuite()).toBe(0);
    expect(await payload(sent)).toEqual({ codeCiphertext: "sealed-code", other: 1 });
  });
});
