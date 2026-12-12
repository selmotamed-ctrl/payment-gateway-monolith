SET lock_timeout = '5s';

-- Prisma models `String[]` as a non-null list. The original incident migration created these
-- columns nullable; no row relies on NULL, so the database is brought back to the Prisma contract.
UPDATE "incidents" SET "affected_services" = ARRAY[]::TEXT[] WHERE "affected_services" IS NULL;
UPDATE "incidents" SET "affected_merchant_ids" = ARRAY[]::UUID[] WHERE "affected_merchant_ids" IS NULL;
UPDATE "incidents" SET "affected_attempt_ids" = ARRAY[]::UUID[] WHERE "affected_attempt_ids" IS NULL;

ALTER TABLE "incidents" ALTER COLUMN "affected_services" SET NOT NULL;
ALTER TABLE "incidents" ALTER COLUMN "affected_merchant_ids" SET NOT NULL;
ALTER TABLE "incidents" ALTER COLUMN "affected_attempt_ids" SET NOT NULL;

UPDATE "schema_versions" SET "version" = 47;
