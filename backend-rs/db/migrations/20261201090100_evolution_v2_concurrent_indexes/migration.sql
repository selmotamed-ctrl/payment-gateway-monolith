-- pgw:no-transaction
-- Online concurrent indexes for Evolution Phase v2 (E-SEC-04, E-DB-01, E-DB-03, E-F01).
SET lock_timeout = '5s';

CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS "access_tokens_public_id_uidx"
  ON "access_tokens" ("public_id")
  WHERE "public_id" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "merchants_contact_email_bidx_idx"
  ON "merchants" ("contact_email_bidx")
  WHERE "contact_email_bidx" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "merchants_tax_id_bidx_idx"
  ON "merchants" ("tax_id_bidx")
  WHERE "tax_id_bidx" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "merchants_registration_no_bidx_idx"
  ON "merchants" ("registration_no_bidx")
  WHERE "registration_no_bidx" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "users_email_bidx_idx"
  ON "users" ("email_bidx")
  WHERE "email_bidx" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "users_phone_bidx_idx"
  ON "users" ("phone_bidx")
  WHERE "phone_bidx" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "payment_attempts_created_at_tz_idx"
  ON "payment_attempts" ("created_at_tz")
  WHERE "created_at_tz" IS NOT NULL;

CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS "platform_settings_scope_key_version_uidx"
  ON "platform_settings" ("key", "scope_type", "scope_id", "version");
