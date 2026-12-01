/**
 * Database preparation commands shared by the dual-database replay.
 *
 * The TypeScript core is migrated with Prisma and the Rust core with `core-rs migrate deploy`;
 * both histories are byte-identical today, so this proves the migrators agree on a fresh database
 * as well as preparing the pair. The same base seed, Fake Rails bridge and development users are
 * then applied to both sides.
 *
 * Every command runs with an explicit `DATABASE_URL` and a development `NODE_ENV`, never with
 * production mode, and its output is redacted before it is logged.
 */

import path from "node:path";
import { runChecked } from "./command";
import { REPO_ROOT, bunBinary, resolveCoreRsCommand } from "./binaries";
import { redactText } from "./redact";
import { connectSql } from "./db-client";

export interface FakeRailsSeedSettings {
  seederToken: string;
  publicBaseUrl: string;
  allowedHosts: string;
}

export interface DatabasePrepContext {
  databaseUrl: string;
  databaseName: string;
  masterKey: string;
  fakeRails: FakeRailsSeedSettings;
  devPassword: string;
  executionPlane: "SANDBOX";
  mtls: {
    ca: string;
    serverCert: string;
    serverKey: string;
  };
}

export interface PrepOptions {
  timeoutMs?: number;
  onLine?: (line: string) => void;
}

const baseEnv = (context: DatabasePrepContext): Record<string, string> => ({
  DATABASE_URL: context.databaseUrl,
  KMS_MASTER_KEY: context.masterKey,
  EXECUTION_PLANE: context.executionPlane,
  MTLS_REQUIRED: "false",
  MTLS_CA_CERT_PATH: context.mtls.ca,
  MTLS_SERVER_CERT_PATH: context.mtls.serverCert,
  MTLS_SERVER_KEY_PATH: context.mtls.serverKey,
  NODE_ENV: "development",
  LOG_LEVEL: "warn",
  FAKE_RAILS_ENABLED: "true",
  FAKE_RAILS_ALLOW_IN_PRODUCTION: "false",
  FAKE_RAILS_PUBLIC_BASE_URL: context.fakeRails.publicBaseUrl,
  FAKE_RAILS_BROWSER_BASE_URL: context.fakeRails.publicBaseUrl,
  FAKE_RAILS_ALLOWED_HOSTS: context.fakeRails.allowedHosts,
  FAKE_RAILS_SEEDER_TOKEN: context.fakeRails.seederToken,
  ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST: "true",
  SANDBOX_DB_NAME: context.databaseName,
  DEV_PASSWORD: context.devPassword,
  DEV_MERCHANT_UNSCOPED: "true",
  SEED_PLAINTEXT_SECRETS: "false",
  BASE_CURRENCY: "LYD",
});

const lineSink = (onLine: ((line: string) => void) | undefined) => {
  if (!onLine) return undefined;
  return (line: string) => {
    const clean = redactText(line);
    if (clean.trim().length > 0) onLine(clean);
  };
};

const prep = (label: string, options: PrepOptions) => ({
  label,
  timeoutMs: options.timeoutMs ?? 240_000,
  onLine: lineSink(options.onLine),
});

/** `bun run migrate-deploy` (Prisma) in `core-back`. */
export const applyPrismaMigrations = async (
  context: DatabasePrepContext,
  options: PrepOptions = {},
): Promise<void> => {
  await runChecked({
    ...prep("prisma migrate deploy", options),
    command: [bunBinary(), "run", "migrate-deploy"],
    cwd: path.join(REPO_ROOT, "core-back"),
    env: baseEnv(context),
  });
};

/** `core-rs migrate deploy` (the Prisma-compatible Rust migrator). */
export const applyRustMigrations = async (
  context: DatabasePrepContext,
  options: PrepOptions = {},
): Promise<void> => {
  const resolved = resolveCoreRsCommand();
  await runChecked({
    ...prep("core-rs migrate deploy", options),
    command: [...resolved.command, "migrate", "deploy"],
    cwd: resolved.cwd,
    env: baseEnv(context),
  });
};

/** `bun prisma/seed.ts` (`core-rs seed base` owns the same seed on the Rust side). */
export const seedBaseWithPrisma = async (
  context: DatabasePrepContext,
  options: PrepOptions = {},
): Promise<void> => {
  await runChecked({
    ...prep("prisma seed", options),
    command: [bunBinary(), "./prisma/seed.ts"],
    cwd: path.join(REPO_ROOT, "core-back"),
    env: baseEnv(context),
  });
};

export const seedBaseWithRust = async (
  context: DatabasePrepContext,
  options: PrepOptions = {},
): Promise<void> => {
  const resolved = resolveCoreRsCommand();
  await runChecked({
    ...prep("core-rs seed base", options),
    command: [...resolved.command, "seed", "base"],
    cwd: resolved.cwd,
    env: baseEnv(context),
  });
};

/** Point the seeded gateways at the shared Fake Rails emulator. */
export const seedFakeRailsWithPrisma = async (
  context: DatabasePrepContext,
  options: PrepOptions = {},
): Promise<void> => {
  await runChecked({
    ...prep("prisma seedFakeRails", options),
    command: [bunBinary(), "./prisma/seedFakeRails.ts"],
    cwd: path.join(REPO_ROOT, "core-back"),
    env: baseEnv(context),
  });
};

export const seedFakeRailsWithRust = async (
  context: DatabasePrepContext,
  options: PrepOptions = {},
): Promise<void> => {
  const resolved = resolveCoreRsCommand();
  await runChecked({
    ...prep("core-rs seed fake-rails", options),
    command: [...resolved.command, "seed", "fake-rails"],
    cwd: resolved.cwd,
    env: baseEnv(context),
  });
};

/** Create the maker/checker/merchant users both cores authenticate in the read matrix. */
export const createDevUsersWithPrisma = async (
  context: DatabasePrepContext,
  options: PrepOptions = {},
): Promise<void> => {
  await runChecked({
    ...prep("prisma create-dev-users", options),
    command: [bunBinary(), "./scripts/create-dev-users.ts"],
    cwd: path.join(REPO_ROOT, "core-back"),
    env: baseEnv(context),
  });
};

export const createDevUsersWithRust = async (
  context: DatabasePrepContext,
  options: PrepOptions = {},
): Promise<void> => {
  const resolved = resolveCoreRsCommand();
  await runChecked({
    ...prep("core-rs admin dev-users", options),
    command: [...resolved.command, "admin", "dev-users"],
    cwd: resolved.cwd,
    env: baseEnv(context),
  });
};

/**
 * Prepare one side end to end. Migrations are applied once by the caller's branch; this applies
 * the shared seeds in dependency order.
 */
export const seedSideBase = async (
  implementation: "ts" | "rs",
  context: DatabasePrepContext,
  options: PrepOptions = {},
): Promise<void> => {
  if (implementation === "ts") {
    await seedBaseWithPrisma(context, options);
    await seedFakeRailsWithPrisma(context, options);
    await createDevUsersWithPrisma(context, options);
  } else {
    await seedBaseWithRust(context, options);
    await seedFakeRailsWithRust(context, options);
    await createDevUsersWithRust(context, options);
  }
};

/**
 * Align the seeded webhook channels with the generic payload the Fake Rails emulator actually
 * sends.
 *
 * The production blueprints correlate a hosted callback on a rail-specific field
 * (`custom_ref`, `merchantRef`, `MerchantReference`, `order.id`) and dedupe on `eventId`.
 * Fake Rails' shared `successBase` payload carries `reference`, `provider_reference`,
 * `transaction_id`, `amount`, `currency` and `env`, so a callback with the production selector
 * cannot be correlated locally. This is an emulator/blueprint integration gap, not a port
 * difference; the harness normalises the channel rows identically on both sides and records the
 * count in the report. Idempotency still uses the emulator's transaction id.
 */
export const alignFakeRailsWebhookSelectors = async (
  context: DatabasePrepContext,
): Promise<number> => {
  const sql = connectSql(context.databaseUrl);
  try {
    const rows = await sql.query<{ id: string }>(
      `UPDATE confirmation_channels
          SET correlation_selector = 'reference',
              dedupe_key_selector = 'transaction_id'
        WHERE type = 'WEBHOOK'
          AND (correlation_selector IS DISTINCT FROM 'reference'
               OR dedupe_key_selector IS DISTINCT FROM 'transaction_id')
        RETURNING id::text AS id`,
    );
    return rows.length;
  } finally {
    await sql.close();
  }
};
