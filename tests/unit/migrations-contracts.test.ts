import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const read = (rel: string): string => readFileSync(join(REPO_ROOT, rel), "utf8");
const readJson = <T>(rel: string): T => JSON.parse(read(rel)) as T;

const MIGRATIONS_DIR = join(REPO_ROOT, "backend-rs/db/migrations");
const MIGRATION_NAMES = readdirSync(MIGRATIONS_DIR, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .sort();
const LAST_MIGRATION = MIGRATION_NAMES.at(-1) as string;

describe("Schema v54 migration contracts", () => {
    test("ordered migrations exist and the SHA-256 manifest covers every file", () => {
        // Derive the expected count from the directory so adding a migration only requires
        // updating the manifest and the Rust history; a hard-coded count made the 60th
        // migration fail CI even though every manifest entry was correct.
        expect(MIGRATION_NAMES.length).toBeGreaterThan(0);
        expect(MIGRATION_NAMES[0]).toBe("20261103000000_postgres18_init");
        expect(LAST_MIGRATION).toBe("20261226092000_plane_fence_update_fast_path");
        expect(MIGRATION_NAMES).toContain("20261203090000_system_finalization_runtime");

        const manifest = read("backend-rs/db/migrations.sha256").trim().split("\n");
        // Every migration plus migration_lock.toml.
        expect(manifest).toHaveLength(MIGRATION_NAMES.length + 1);
        const entries = new Map<string, string>();
        for (const line of manifest) {
            const match = /^([0-9a-f]{64}) {2}\.\/(.+)$/.exec(line);
            expect(match, `unparseable manifest line: ${line}`).not.toBeNull();
            entries.set((match as RegExpExecArray)[2], (match as RegExpExecArray)[1]);
        }
        expect(entries.size).toBe(MIGRATION_NAMES.length + 1);
        expect(entries.has("migration_lock.toml")).toBe(true);

        for (const name of MIGRATION_NAMES) {
            const relative = `${name}/migration.sql`;
            const expected = entries.get(relative);
            expect(expected, `${relative} must be listed in migrations.sha256`).toBeDefined();
            const actual = createHash("sha256")
                .update(readFileSync(join(MIGRATIONS_DIR, name, "migration.sql")))
                .digest("hex");
            expect(actual, `${relative} hash drifted from the manifest`).toBe(expected);
        }
    });

    test("the final follow-up is an out-of-transaction migration with the dedupe table, refresh columns, wire-log index and webhook attempt fields", () => {
        const sql = read(
            "backend-rs/db/migrations/20261203100000_finalization_followups/migration.sql",
        );

        // `CREATE INDEX CONCURRENTLY` cannot run inside a transaction; the directive must be first.
        expect(sql.trimStart().startsWith("-- pgw:no-transaction")).toBe(true);
        expect(sql).toContain("CREATE INDEX CONCURRENTLY IF NOT EXISTS");
        expect(sql).toContain("CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS");

        // Deny-by-default dedupe registry for the v2 inbox (the partition cannot carry a stable key).
        expect(sql).toContain('CREATE TABLE IF NOT EXISTS "inbound_event_dedupe"');
        expect(sql).toContain('"gateway_code" text NOT NULL');
        expect(sql).toContain('"dedupe_key" text NOT NULL');
        expect(sql).toContain('"event_id" bigint NOT NULL');
        expect(sql).toContain('"inbound_event_dedupe_pkey" PRIMARY KEY ("gateway_code", "dedupe_key")');
        expect(sql).toContain('"inbound_event_dedupe_created_idx"');

        // Webhook delivery attempts gain the identifiers operators need.
        expect(sql).toContain('ALTER TABLE "webhook_delivery_attempts"');
        expect(sql).toContain('ADD COLUMN IF NOT EXISTS "request_id" text');
        expect(sql).toContain('ADD COLUMN IF NOT EXISTS "error_message" text');
        expect(sql).toContain('"webhook_delivery_attempts_delivery_attempt_key"');
        expect(sql).toContain('("delivery_id", "attempt_no")');

        // Gateway wire logs are listed by gateway (the admin handler filters gateway_id).
        expect(sql).toContain('"gateway_wire_logs_gateway_created_idx"');
        expect(sql).toContain('("gateway_id", "created_at" DESC)');

        // Refresh families carry MFA completion for rotation continuity.
        expect(sql).toContain('ALTER TABLE "refresh_token_families"');
        expect(sql).toContain('"mfa_completed" boolean NOT NULL DEFAULT false');
        expect(sql).toContain('"last_used_at" timestamptz(3)');
        expect(sql).toContain('"refresh_token_families_expiry_idx"');
        expect(sql).toContain('WHERE "revoked" = false');
    });

    test("the generated schema catalog and snapshot agree on version 54 and 158 models", () => {
        const catalog = readJson<{
            schemaVersion: number;
            models: Array<{ name: string; table: string }>;
            enums: Array<{ name: string }>;
        }>("backend-rs/db/report-schema-catalog.json");
        expect(catalog.schemaVersion).toBe(54);
        expect(catalog.models).toHaveLength(158);
        expect(catalog.enums.length).toBe(133);

        const snapshot = read("backend-rs/db/schema-snapshot.sql");
        expect(snapshot).toContain("CREATE TABLE public.inbound_event_dedupe");
        expect(snapshot).toContain("inbound_event_dedupe_pkey PRIMARY KEY (gateway_code, dedupe_key)");
        expect(snapshot).toContain(
            "CREATE INDEX gateway_wire_logs_gateway_created_idx ON public.gateway_wire_logs USING btree (gateway_id, created_at DESC)",
        );
        expect(snapshot).toContain("refresh_token_families_expiry_idx");
        expect(snapshot).toContain("webhook_delivery_attempts_delivery_attempt_key");

        // Every catalog model is a real table in the snapshot.
        for (const model of catalog.models) {
            expect(snapshot, `${model.name} table missing from schema-snapshot.sql`).toContain(
                `CREATE TABLE public.${model.table} (`,
            );
        }
    });

    test("the boot schema gate, migration history test and generated metadata all pin schema 54", () => {
        const meta = read("backend-rs/crates/pg-types/src/generated/meta.rs");
        expect(meta).toContain("pub const REQUIRED_SCHEMA_VERSION: u32 = 54;");
        expect(meta).toContain("pub const GENERATED_SCHEMA_VERSION: u32 = 54;");
        expect(meta).toContain("assert_eq!(TABLES.len(), 158);");

        const history = read("backend-rs/bins/core-rs/src/migrate/history.rs");
        expect(history).toContain(`${MIGRATION_NAMES.length},`);
        expect(history).toContain(`"${LAST_MIGRATION}"`);

        const schemaCheck = read("backend-rs/bins/core-rs/src/migrate/schema_check.rs");
        expect(schemaCheck).toContain("assert_eq!(expected.tables.len(), 158);");
    });

    test("sandbox refund operations migration is concurrent-safe and adds durable intent columns", () => {
        const sql = read(
            "backend-rs/db/migrations/20261218100000_sandbox_refund_operations/migration.sql",
        );
        expect(sql.trimStart().startsWith("-- pgw:no-transaction")).toBe(true);
        expect(sql).toContain('ADD COLUMN IF NOT EXISTS "provider_operation_state" TEXT');
        expect(sql).toContain('ADD COLUMN IF NOT EXISTS "client_idempotency_key" TEXT');
        expect(sql).toContain('ADD COLUMN IF NOT EXISTS "provider_idempotency_key" TEXT');
        expect(sql).toContain("CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS");
        expect(sql).toContain("CREATE INDEX CONCURRENTLY IF NOT EXISTS");
        expect(sql).toContain('UPDATE "schema_versions" SET "version" = 54 WHERE "id" = 1;');
    });

    test("crypto profile tolerance migration persists the bounded column with a 300 default", () => {
        const sql = read(
            "backend-rs/db/migrations/20261217130000_crypto_profile_tolerance_seconds/migration.sql",
        );
        expect(sql).toContain(
            'ADD COLUMN IF NOT EXISTS "tolerance_seconds" INTEGER NOT NULL DEFAULT 300',
        );
        expect(sql).toContain("crypto_profiles_tolerance_seconds_check");
        expect(sql).toContain(
            'CHECK ("tolerance_seconds" >= 0 AND "tolerance_seconds" <= 86400)',
        );
        expect(sql).toContain('UPDATE "schema_versions" SET "version" = 53 WHERE "id" = 1;');

        const snapshot = read("backend-rs/db/schema-snapshot.sql");
        expect(snapshot).toContain("tolerance_seconds integer DEFAULT 300 NOT NULL");
        expect(snapshot).toContain("crypto_profiles_tolerance_seconds_check");
    });

    test("runtime reliability migration adds the attempt detail and inbound lease columns", () => {
        const sql = read(
            "backend-rs/db/migrations/20261203090000_system_finalization_runtime/migration.sql",
        );
        expect(sql).toContain('ALTER TABLE "payment_attempt_details"');
        expect(sql).toContain('ADD COLUMN IF NOT EXISTS "public_outputs" jsonb');
        expect(sql).toContain('ADD COLUMN IF NOT EXISTS "rail_metadata" jsonb');
        expect(sql).toContain('ALTER TABLE "inbound_events_v2"');
        expect(sql).toContain('ADD COLUMN IF NOT EXISTS "claimed_at" timestamptz(3)');
        expect(sql).toContain('ADD COLUMN IF NOT EXISTS "claimed_by" text');

        // The worker actually claims with the lease and finalizes only while it owns the claim.
        const inbox = read("backend-rs/crates/pg-workers/src/inbox.rs");
        expect(inbox).toContain("claimed_at");
        expect(inbox).toContain("claimed_by");
        expect(inbox).toContain("PROCESSING");
        expect(inbox).toContain("signature_verified");
        expect(inbox).toContain("COALESCE($5, signature_verified)");
    });
});
