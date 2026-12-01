import { PrismaPg } from "@prisma/adapter-pg";
import { PrismaClient } from "../../generated/prisma/client";
import { env } from "../../lib/env";
import {
  buildPostgresPoolConfig,
  isPostgresUrl,
} from "../../lib/db/connectionConfig";
import { pinUtcInConnectionUrl } from "../../lib/storageEngine/utcSession";
import { prismaTransactionOptions } from "../../lib/db/waitBudgets";

let baseClientInstance: PrismaClient | undefined;

/**
 * S-DB-15: every base-client connection starts in UTC, like the storage-engine
 * pools. Without this the `timestamp without time zone` columns depend on the
 * server/role `TimeZone` for every route that uses the base client.
 */
export const baseClientUrl = (databaseUrl: string): string => pinUtcInConnectionUrl(databaseUrl);

const adapterFor = (databaseUrl: string) => {
  if (!isPostgresUrl(databaseUrl)) {
    throw new Error("DATABASE_URL must be a PostgreSQL URL");
  }
  return new PrismaPg(buildPostgresPoolConfig(baseClientUrl(databaseUrl)));
};

export const createClientForUrl = (databaseUrl: string): PrismaClient =>
  new PrismaClient({
    adapter: adapterFor(databaseUrl),
    log: [],
    // Only when PG_TX_MAX_WAIT_MS is set (tests); otherwise Prisma's own defaults.
    ...(prismaTransactionOptions() ? { transactionOptions: prismaTransactionOptions() } : {}),
  });

export const createBaseClient = (): PrismaClient => createClientForUrl(env.DATABASE_URL);

export const getBaseClient = (): PrismaClient => {
  if (!baseClientInstance) {
    baseClientInstance = createBaseClient();
  }
  return baseClientInstance;
};
