-- Persist the crypto-profile tolerance (schema 53).
--
-- The admin gateway wizard edits `toleranceSeconds` on every crypto profile, but the value was
-- hard-coded to 300 by the read projection and discarded by the write handlers. Add the column
-- with the existing default so seeded and imported profiles keep 300 unless they set one, and
-- bound it to one day to match the admin contract (0..86400).

SET lock_timeout = '5s';

ALTER TABLE "crypto_profiles"
  ADD COLUMN IF NOT EXISTS "tolerance_seconds" INTEGER NOT NULL DEFAULT 300;

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
     WHERE conname = 'crypto_profiles_tolerance_seconds_check'
  ) THEN
    ALTER TABLE "crypto_profiles"
      ADD CONSTRAINT "crypto_profiles_tolerance_seconds_check"
      CHECK ("tolerance_seconds" >= 0 AND "tolerance_seconds" <= 86400);
  END IF;
END $$;

UPDATE "schema_versions" SET "version" = 53 WHERE "id" = 1;
