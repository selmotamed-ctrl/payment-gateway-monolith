-- Provider identity, execution-plane hardening and provider policy enforcement (schema 51).
--
-- Adds the explicit ProviderSource/ProviderEnvironment classification to provider integrations,
-- snapshots it onto attempts, wire logs and routes, binds provider environment configs and
-- confirmation channels to the immutable execution plane, and replaces the old mutable
-- session-GUC/URL-substring guard with owner-maintained policy metadata and unconditional fences.
--
-- Fresh provisioning/reseed is the supported migration path for pre-existing development data;
-- the backfill below is safe for empty databases and converts legacy rows where possible.

SET lock_timeout = '5s';

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_type WHERE typname = 'ProviderSource') THEN
    CREATE TYPE "ProviderSource" AS ENUM ('EMULATED_FAKE_RAILS', 'OFFICIAL_PROVIDER');
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_type WHERE typname = 'ProviderEnvironment') THEN
    CREATE TYPE "ProviderEnvironment" AS ENUM ('EMULATOR', 'SANDBOX', 'PRODUCTION');
  END IF;
END $$;

ALTER TABLE "system_execution_plane"
  ADD COLUMN IF NOT EXISTS "allow_official_sandbox_on_live" BOOLEAN NOT NULL DEFAULT FALSE;

ALTER TABLE "gateways"
  ADD COLUMN IF NOT EXISTS "provider_family" TEXT,
  ADD COLUMN IF NOT EXISTS "provider_source" "ProviderSource",
  ADD COLUMN IF NOT EXISTS "provider_environment" "ProviderEnvironment",
  ADD COLUMN IF NOT EXISTS "provenance" TEXT,
  ADD COLUMN IF NOT EXISTS "contract_version" TEXT,
  ADD COLUMN IF NOT EXISTS "contract_hash" TEXT;

ALTER TABLE "confirmation_channels"
  ADD COLUMN IF NOT EXISTS "execution_plane" "GatewayEnvironmentType";

ALTER TABLE "payment_attempts"
  ADD COLUMN IF NOT EXISTS "provider_source" "ProviderSource",
  ADD COLUMN IF NOT EXISTS "provider_environment" "ProviderEnvironment";

ALTER TABLE "gateway_wire_logs"
  ADD COLUMN IF NOT EXISTS "provider_source" "ProviderSource",
  ADD COLUMN IF NOT EXISTS "provider_environment" "ProviderEnvironment";

ALTER TABLE "rail_routes"
  ADD COLUMN IF NOT EXISTS "provider_source" "ProviderSource",
  ADD COLUMN IF NOT EXISTS "provider_environment" "ProviderEnvironment";

-- Backfill the provider classification from the legacy URLs and execution plane. This only
-- exists to keep existing development databases readable; fresh deploys seed explicit classes.
DO $$
DECLARE
  v_plane VARCHAR(16);
  v_allow_fake BOOLEAN;
  v_allow_official_sandbox BOOLEAN;
  v_live_fake_count INTEGER;
BEGIN
  SELECT "plane", "allow_fake_rails", "allow_official_sandbox_on_live"
    INTO v_plane, v_allow_fake, v_allow_official_sandbox
    FROM "system_execution_plane"
   WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing; run pgctl up --fresh --force-fresh or provision a fresh database'
      USING ERRCODE = 'P0001';
  END IF;

  SELECT count(*) INTO v_live_fake_count
    FROM "gateways" g
   WHERE v_plane = 'LIVE'
     AND EXISTS (
       SELECT 1
         FROM "gateway_versions" v
         JOIN "gateway_environments" e ON e."gateway_version_id" = v."id"
        WHERE v."gateway_id" = g."id"
          AND (e."base_urls"::text ILIKE '%fake-rails%' OR e."base_urls"::text ILIKE '%fakerails%')
     );
  IF v_plane = 'LIVE' AND NOT v_allow_fake AND v_live_fake_count > 0 THEN
    RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: % legacy Fake Rails gateway(s) exist in the Live database without explicit testing-server flags; reset and reseed the development database with `pgctl up --fresh --force-fresh` or provision a fresh database', v_live_fake_count
      USING ERRCODE = 'P0001';
  END IF;

  UPDATE "gateways" g
     SET "provider_family" = COALESCE(NULLIF(g."provider_family", ''), g."code"),
         "provider_source" = CASE
           WHEN v_plane = 'SANDBOX' THEN
             CASE WHEN EXISTS (
               SELECT 1
                 FROM "gateway_versions" v
                 JOIN "gateway_environments" e ON e."gateway_version_id" = v."id"
                WHERE v."gateway_id" = g."id"
                  AND (e."base_urls"::text ILIKE '%fake-rails%' OR e."base_urls"::text ILIKE '%fakerails%')
             ) THEN 'EMULATED_FAKE_RAILS'::"ProviderSource"
             ELSE 'OFFICIAL_PROVIDER'::"ProviderSource" END
           WHEN v_allow_fake AND EXISTS (
             SELECT 1
               FROM "gateway_versions" v
               JOIN "gateway_environments" e ON e."gateway_version_id" = v."id"
              WHERE v."gateway_id" = g."id"
                AND (e."base_urls"::text ILIKE '%fake-rails%' OR e."base_urls"::text ILIKE '%fakerails%')
           ) THEN 'EMULATED_FAKE_RAILS'::"ProviderSource"
           ELSE 'OFFICIAL_PROVIDER'::"ProviderSource" END,
         "provider_environment" = CASE
           WHEN v_plane = 'SANDBOX' THEN
             CASE WHEN EXISTS (
               SELECT 1
                 FROM "gateway_versions" v
                 JOIN "gateway_environments" e ON e."gateway_version_id" = v."id"
                WHERE v."gateway_id" = g."id"
                  AND (e."base_urls"::text ILIKE '%fake-rails%' OR e."base_urls"::text ILIKE '%fakerails%')
             ) THEN 'EMULATOR'::"ProviderEnvironment"
             ELSE 'SANDBOX'::"ProviderEnvironment" END
           WHEN v_allow_fake AND EXISTS (
             SELECT 1
               FROM "gateway_versions" v
               JOIN "gateway_environments" e ON e."gateway_version_id" = v."id"
              WHERE v."gateway_id" = g."id"
                AND (e."base_urls"::text ILIKE '%fake-rails%' OR e."base_urls"::text ILIKE '%fakerails%')
           ) THEN 'EMULATOR'::"ProviderEnvironment"
           ELSE 'PRODUCTION'::"ProviderEnvironment" END,
         "provenance" = COALESCE(NULLIF(g."provenance", ''), 'SEED')
   WHERE g."provider_source" IS NULL OR g."provider_environment" IS NULL
      OR g."provider_family" IS NULL OR g."provenance" IS NULL;

  -- One endpoint profile per integration: the DB plane owns the retained environment/auth row.
  DELETE FROM "gateway_environments" e
   USING "gateway_versions" v
   WHERE v."id" = e."gateway_version_id"
     AND e."env"::text <> v_plane;
  DELETE FROM "gateway_auth" a
   USING "gateway_versions" v
   WHERE v."id" = a."gateway_version_id"
     AND a."env" <> v_plane;
  DELETE FROM "credential_sets" c
   WHERE c."env"::text <> v_plane;

  UPDATE "confirmation_channels" c
     SET "execution_plane" = COALESCE(c."execution_plane", v_plane::"GatewayEnvironmentType")
   WHERE c."execution_plane" IS NULL;

  UPDATE "rail_routes" r
     SET "provider_source" = g."provider_source",
         "provider_environment" = g."provider_environment"
    FROM "gateways" g
   WHERE g."id" = r."gateway_id"
     AND (r."provider_source" IS NULL OR r."provider_environment" IS NULL);
  UPDATE "rail_routes"
     SET "provider_source" = 'OFFICIAL_PROVIDER',
         "provider_environment" = CASE WHEN v_plane = 'SANDBOX' THEN 'SANDBOX'::"ProviderEnvironment" ELSE 'PRODUCTION'::"ProviderEnvironment" END
   WHERE "provider_source" IS NULL OR "provider_environment" IS NULL;

  UPDATE "payment_attempts" a
     SET "provider_source" = g."provider_source",
         "provider_environment" = g."provider_environment"
    FROM "gateway_versions" v
    JOIN "gateways" g ON g."id" = v."gateway_id"
   WHERE v."id" = a."gateway_version_id"
     AND (a."provider_source" IS NULL OR a."provider_environment" IS NULL);
  UPDATE "payment_attempts"
     SET "provider_source" = 'OFFICIAL_PROVIDER',
         "provider_environment" = CASE WHEN v_plane = 'SANDBOX' THEN 'SANDBOX'::"ProviderEnvironment" ELSE 'PRODUCTION'::"ProviderEnvironment" END
   WHERE "provider_source" IS NULL OR "provider_environment" IS NULL;

  UPDATE "gateway_wire_logs" w
     SET "provider_source" = COALESCE(a."provider_source", g."provider_source"),
         "provider_environment" = COALESCE(a."provider_environment", g."provider_environment")
    FROM "gateway_wire_logs" base
    LEFT JOIN "payment_attempts" a ON a."id" = base."attempt_id"
    LEFT JOIN "gateways" g ON g."id" = base."gateway_id"
   WHERE base."id" = w."id"
     AND (w."provider_source" IS NULL OR w."provider_environment" IS NULL);
END $$;

ALTER TABLE "gateways"
  ALTER COLUMN "provider_family" SET NOT NULL,
  ALTER COLUMN "provider_source" SET NOT NULL,
  ALTER COLUMN "provider_environment" SET NOT NULL,
  ALTER COLUMN "provenance" SET NOT NULL;

ALTER TABLE "confirmation_channels"
  ALTER COLUMN "execution_plane" SET NOT NULL;

ALTER TABLE "payment_attempts"
  ALTER COLUMN "provider_source" SET NOT NULL,
  ALTER COLUMN "provider_environment" SET NOT NULL;

ALTER TABLE "rail_routes"
  ALTER COLUMN "provider_source" SET NOT NULL,
  ALTER COLUMN "provider_environment" SET NOT NULL;

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'gateways_provider_pair_check') THEN
    ALTER TABLE "gateways"
      ADD CONSTRAINT "gateways_provider_pair_check" CHECK (
        ("provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource" AND "provider_environment" = 'EMULATOR'::"ProviderEnvironment")
        OR ("provider_source" = 'OFFICIAL_PROVIDER'::"ProviderSource" AND "provider_environment" IN ('SANDBOX'::"ProviderEnvironment", 'PRODUCTION'::"ProviderEnvironment"))
      );
  END IF;
END $$;

-- Provider indexes are created concurrently in 20261217091000_provider_identity_indexes.

-- Replace the old URL-substring gateway fence with explicit classification enforcement.
DROP TRIGGER IF EXISTS trg_fence_fake_rails_gateways ON "gateways";
DROP TRIGGER IF EXISTS trg_fence_fake_rails_gateway_environments ON "gateway_environments";
DROP FUNCTION IF EXISTS enforce_no_fake_rails_on_live_plane();

CREATE OR REPLACE FUNCTION enforce_provider_identity_gateways()
RETURNS TRIGGER AS $$
DECLARE
  v_plane VARCHAR(16);
  v_allow_fake BOOLEAN;
  v_allow_official_sandbox BOOLEAN;
BEGIN
  SELECT "plane", "allow_fake_rails", "allow_official_sandbox_on_live"
    INTO v_plane, v_allow_fake, v_allow_official_sandbox
    FROM "system_execution_plane"
   WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;

  IF TG_OP = 'INSERT' THEN
    IF NEW."provider_family" IS NULL OR btrim(NEW."provider_family") = '' THEN
      NEW."provider_family" := NEW."code";
    END IF;
    IF NEW."provider_source" IS NULL AND NEW."provider_environment" IS NULL THEN
      IF v_plane = 'SANDBOX' THEN
        NEW."provider_source" := 'EMULATED_FAKE_RAILS'::"ProviderSource";
        NEW."provider_environment" := 'EMULATOR'::"ProviderEnvironment";
      ELSE
        NEW."provider_source" := 'OFFICIAL_PROVIDER'::"ProviderSource";
        NEW."provider_environment" := 'PRODUCTION'::"ProviderEnvironment";
      END IF;
    ELSIF NEW."provider_source" IS NULL THEN
      NEW."provider_source" := CASE
        WHEN NEW."provider_environment" = 'EMULATOR'::"ProviderEnvironment" THEN 'EMULATED_FAKE_RAILS'::"ProviderSource"
        ELSE 'OFFICIAL_PROVIDER'::"ProviderSource" END;
    ELSIF NEW."provider_environment" IS NULL THEN
      NEW."provider_environment" := CASE
        WHEN NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource" THEN 'EMULATOR'::"ProviderEnvironment"
        WHEN v_plane = 'SANDBOX' THEN 'SANDBOX'::"ProviderEnvironment"
        ELSE 'PRODUCTION'::"ProviderEnvironment" END;
    END IF;
    IF NEW."provenance" IS NULL OR btrim(NEW."provenance") = '' THEN
      NEW."provenance" := 'SEED';
    END IF;
  ELSE
    -- Classification is immutable. A new source/environment requires a new integration row.
    IF OLD."provider_source" IS DISTINCT FROM NEW."provider_source"
       OR OLD."provider_environment" IS DISTINCT FROM NEW."provider_environment"
       OR OLD."provider_family" IS DISTINCT FROM NEW."provider_family" THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: provider classification on gateway % is immutable; create a new integration instead', OLD."id"
        USING ERRCODE = 'P0001';
    END IF;
    NEW."provenance" := COALESCE(NEW."provenance", OLD."provenance");
    NEW."contract_version" := COALESCE(NEW."contract_version", OLD."contract_version");
    NEW."contract_hash" := COALESCE(NEW."contract_hash", OLD."contract_hash");
  END IF;

  IF NOT (
    (NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource" AND NEW."provider_environment" = 'EMULATOR'::"ProviderEnvironment")
    OR (NEW."provider_source" = 'OFFICIAL_PROVIDER'::"ProviderSource" AND NEW."provider_environment" IN ('SANDBOX'::"ProviderEnvironment", 'PRODUCTION'::"ProviderEnvironment"))
  ) THEN
    RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: illegal provider classification %/% for gateway %',
      NEW."provider_source", NEW."provider_environment", NEW."code"
      USING ERRCODE = 'P0001';
  END IF;

  IF v_plane = 'SANDBOX' THEN
    IF NOT (
      (NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource" AND NEW."provider_environment" = 'EMULATOR'::"ProviderEnvironment")
      OR (NEW."provider_source" = 'OFFICIAL_PROVIDER'::"ProviderSource" AND NEW."provider_environment" = 'SANDBOX'::"ProviderEnvironment")
    ) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: provider class %/% is forbidden in the Sandbox execution plane',
        NEW."provider_source", NEW."provider_environment"
        USING ERRCODE = 'P0001';
    END IF;
  ELSE
    IF NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource"
       AND NOT COALESCE(v_allow_fake, FALSE) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: emulated Fake Rails providers require an explicitly attested testing-server Live plane'
        USING ERRCODE = 'P0001';
    END IF;
    IF NEW."provider_source" = 'OFFICIAL_PROVIDER'::"ProviderSource"
       AND NEW."provider_environment" = 'SANDBOX'::"ProviderEnvironment"
       AND NOT COALESCE(v_allow_official_sandbox, FALSE) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: official provider sandbox APIs on the Live plane require allow_official_sandbox_on_live (testing server only)'
        USING ERRCODE = 'P0001';
    END IF;
  END IF;
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER trg_provider_identity_gateways
  BEFORE INSERT OR UPDATE ON "gateways"
  FOR EACH ROW EXECUTE FUNCTION enforce_provider_identity_gateways();

-- Child rows inherit the integration classification and must use the database execution plane.
CREATE OR REPLACE FUNCTION enforce_provider_child_policy()
RETURNS TRIGGER AS $$
DECLARE
  v_plane VARCHAR(16);
  v_source "ProviderSource";
  v_environment "ProviderEnvironment";
  v_gateway_id UUID;
  v_version_id UUID;
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;

  IF TG_TABLE_NAME = 'gateway_environments' THEN
    IF NEW."env"::text <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: gateway_environments.env=% must equal database plane %', NEW."env", v_plane
        USING ERRCODE = 'P0001';
    END IF;
    SELECT v."gateway_id" INTO v_gateway_id FROM "gateway_versions" v WHERE v."id" = NEW."gateway_version_id";
  ELSIF TG_TABLE_NAME = 'gateway_auth' THEN
    IF NEW."env" <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: gateway_auth.env=% must equal database plane %', NEW."env", v_plane
        USING ERRCODE = 'P0001';
    END IF;
    SELECT v."gateway_id" INTO v_gateway_id FROM "gateway_versions" v WHERE v."id" = NEW."gateway_version_id";
  ELSIF TG_TABLE_NAME = 'credential_sets' THEN
    IF NEW."env"::text <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: credential_sets.env=% must equal database plane %', NEW."env", v_plane
        USING ERRCODE = 'P0001';
    END IF;
    v_gateway_id := NEW."gateway_id";
  ELSIF TG_TABLE_NAME = 'confirmation_channels' THEN
    IF NEW."execution_plane" IS NULL THEN
      NEW."execution_plane" := v_plane::"GatewayEnvironmentType";
    ELSIF NEW."execution_plane"::text <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: confirmation_channels.execution_plane=% must equal database plane %', NEW."execution_plane", v_plane
        USING ERRCODE = 'P0001';
    END IF;
    SELECT v."gateway_id" INTO v_gateway_id FROM "gateway_versions" v WHERE v."id" = NEW."gateway_version_id";
  ELSIF TG_TABLE_NAME = 'rail_routes' THEN
    v_gateway_id := NEW."gateway_id";
  END IF;

  IF v_gateway_id IS NOT NULL THEN
    SELECT g."provider_source", g."provider_environment" INTO v_source, v_environment
      FROM "gateways" g WHERE g."id" = v_gateway_id;
    IF TG_TABLE_NAME = 'rail_routes' THEN
      IF NEW."provider_source" IS NULL THEN NEW."provider_source" := v_source; END IF;
      IF NEW."provider_environment" IS NULL THEN NEW."provider_environment" := v_environment; END IF;
      IF NEW."provider_source" IS DISTINCT FROM v_source OR NEW."provider_environment" IS DISTINCT FROM v_environment THEN
        RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: rail route classification %/% must match its gateway %/%',
          NEW."provider_source", NEW."provider_environment", v_source, v_environment
          USING ERRCODE = 'P0001';
      END IF;
    END IF;
  END IF;
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_provider_child_gateway_environments ON "gateway_environments";
CREATE TRIGGER trg_provider_child_gateway_environments
  BEFORE INSERT OR UPDATE ON "gateway_environments"
  FOR EACH ROW EXECUTE FUNCTION enforce_provider_child_policy();
DROP TRIGGER IF EXISTS trg_provider_child_gateway_auth ON "gateway_auth";
CREATE TRIGGER trg_provider_child_gateway_auth
  BEFORE INSERT OR UPDATE ON "gateway_auth"
  FOR EACH ROW EXECUTE FUNCTION enforce_provider_child_policy();
DROP TRIGGER IF EXISTS trg_provider_child_credential_sets ON "credential_sets";
CREATE TRIGGER trg_provider_child_credential_sets
  BEFORE INSERT OR UPDATE ON "credential_sets"
  FOR EACH ROW EXECUTE FUNCTION enforce_provider_child_policy();
DROP TRIGGER IF EXISTS trg_provider_child_confirmation_channels ON "confirmation_channels";
CREATE TRIGGER trg_provider_child_confirmation_channels
  BEFORE INSERT OR UPDATE ON "confirmation_channels"
  FOR EACH ROW EXECUTE FUNCTION enforce_provider_child_policy();
DROP TRIGGER IF EXISTS trg_provider_child_rail_routes ON "rail_routes";
CREATE TRIGGER trg_provider_child_rail_routes
  BEFORE INSERT OR UPDATE ON "rail_routes"
  FOR EACH ROW EXECUTE FUNCTION enforce_provider_child_policy();

-- Attempts and wire logs snapshot the provider identity. Updates may not rewrite the snapshot.
CREATE OR REPLACE FUNCTION populate_attempt_provider_identity()
RETURNS TRIGGER AS $$
DECLARE
  v_plane VARCHAR(16);
  v_allow_fake BOOLEAN;
  v_allow_official_sandbox BOOLEAN;
  v_source "ProviderSource";
  v_environment "ProviderEnvironment";
BEGIN
  IF TG_OP = 'UPDATE' THEN
    IF (OLD."provider_source" IS DISTINCT FROM NEW."provider_source" AND NEW."provider_source" IS NOT NULL)
       OR (OLD."provider_environment" IS DISTINCT FROM NEW."provider_environment" AND NEW."provider_environment" IS NOT NULL) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: attempt provider identity snapshot is immutable'
        USING ERRCODE = 'P0001';
    END IF;
    NEW."provider_source" := OLD."provider_source";
    NEW."provider_environment" := OLD."provider_environment";
    RETURN NEW;
  END IF;
  SELECT "plane", "allow_fake_rails", "allow_official_sandbox_on_live"
    INTO v_plane, v_allow_fake, v_allow_official_sandbox
    FROM "system_execution_plane" WHERE "id" = 1;
  IF NEW."provider_source" IS NULL OR NEW."provider_environment" IS NULL THEN
    SELECT g."provider_source", g."provider_environment" INTO v_source, v_environment
      FROM "gateway_versions" v JOIN "gateways" g ON g."id" = v."gateway_id"
     WHERE v."id" = NEW."gateway_version_id";
    NEW."provider_source" := COALESCE(NEW."provider_source", v_source,
      CASE WHEN v_plane = 'SANDBOX' THEN 'EMULATED_FAKE_RAILS'::"ProviderSource" ELSE 'OFFICIAL_PROVIDER'::"ProviderSource" END);
    NEW."provider_environment" := COALESCE(NEW."provider_environment", v_environment,
      CASE WHEN v_plane = 'SANDBOX' THEN 'EMULATOR'::"ProviderEnvironment" ELSE 'PRODUCTION'::"ProviderEnvironment" END);
  END IF;
  IF NOT (
    (NEW."provider_source" = 'EMULATED_FAKE_RAILS'::"ProviderSource" AND NEW."provider_environment" = 'EMULATOR'::"ProviderEnvironment")
    OR (NEW."provider_source" = 'OFFICIAL_PROVIDER'::"ProviderSource" AND NEW."provider_environment" IN ('SANDBOX'::"ProviderEnvironment", 'PRODUCTION'::"ProviderEnvironment"))
  ) THEN
    RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: illegal provider classification on payment attempt'
      USING ERRCODE = 'P0001';
  END IF;
  IF v_plane = 'SANDBOX' THEN
    IF NEW."provider_source" = 'OFFICIAL_PROVIDER' AND NEW."provider_environment" = 'PRODUCTION' THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: official production provider cannot be snapshotted in Sandbox'
        USING ERRCODE = 'P0001';
    END IF;
  ELSE
    IF NEW."provider_source" = 'EMULATED_FAKE_RAILS' AND NOT COALESCE(v_allow_fake, FALSE) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: emulated provider cannot be snapshotted on the Live plane without a testing-server attestation'
        USING ERRCODE = 'P0001';
    END IF;
    IF NEW."provider_source" = 'OFFICIAL_PROVIDER' AND NEW."provider_environment" = 'SANDBOX'
       AND NOT COALESCE(v_allow_official_sandbox, FALSE) THEN
      RAISE EXCEPTION 'PROVIDER_POLICY_VIOLATION: official sandbox provider cannot be snapshotted on the Live plane without allow_official_sandbox_on_live'
        USING ERRCODE = 'P0001';
    END IF;
  END IF;
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_provider_identity_payment_attempts ON "payment_attempts";
CREATE TRIGGER trg_provider_identity_payment_attempts
  BEFORE INSERT OR UPDATE ON "payment_attempts"
  FOR EACH ROW EXECUTE FUNCTION populate_attempt_provider_identity();

CREATE OR REPLACE FUNCTION populate_wire_log_provider_identity()
RETURNS TRIGGER AS $$
BEGIN
  IF NEW."provider_source" IS NULL OR NEW."provider_environment" IS NULL THEN
    SELECT COALESCE(a."provider_source", g."provider_source"),
           COALESCE(a."provider_environment", g."provider_environment")
      INTO NEW."provider_source", NEW."provider_environment"
      FROM (SELECT 1) AS _one
      LEFT JOIN "payment_attempts" a ON a."id" = NEW."attempt_id"
      LEFT JOIN "gateways" g ON g."id" = NEW."gateway_id";
  END IF;
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_provider_identity_gateway_wire_logs ON "gateway_wire_logs";
CREATE TRIGGER trg_provider_identity_gateway_wire_logs
  BEFORE INSERT ON "gateway_wire_logs"
  FOR EACH ROW EXECUTE FUNCTION populate_wire_log_provider_identity();

-- Harden system_execution_plane: only the table owner (or a superuser) may mutate the plane
-- metadata; runtime service roles get SELECT only.
CREATE OR REPLACE FUNCTION guard_system_execution_plane()
RETURNS TRIGGER AS $$
DECLARE
  v_owner OID;
BEGIN
  SELECT c.relowner INTO v_owner
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
   WHERE n.nspname = 'public' AND c.relname = 'system_execution_plane';
  IF NOT COALESCE(pg_has_role(current_user, v_owner, 'MEMBER'), FALSE) THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane is owner-maintained; runtime role % cannot modify execution-plane policy', current_user
      USING ERRCODE = 'P0001';
  END IF;
  RETURN COALESCE(NEW, OLD);
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_guard_system_execution_plane ON "system_execution_plane";
CREATE TRIGGER trg_guard_system_execution_plane
  BEFORE INSERT OR UPDATE OR DELETE ON "system_execution_plane"
  FOR EACH ROW EXECUTE FUNCTION guard_system_execution_plane();

DO $$
DECLARE
  r TEXT;
BEGIN
  REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON "system_execution_plane" FROM PUBLIC;
  FOREACH r IN ARRAY ARRAY[
    'pgw_app', 'pgw_app_login', 'pgw_worker_login', 'pgw_worker_rt',
    'pgw_core_rt', 'pgw_merchant_rt', 'pgw_sandbox', 'pgw_sandbox_session',
    'pgw_audit_user', 'pgw_logs_user'
  ] LOOP
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = r) THEN
      EXECUTE format('REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON "system_execution_plane" FROM %I', r);
      EXECUTE format('GRANT SELECT ON "system_execution_plane" TO %I', r);
    END IF;
  END LOOP;
END $$;

-- The old strict-mode GUC was session-settable. Fences are now unconditional.
CREATE OR REPLACE FUNCTION enforce_execution_plane_env_fence()
RETURNS TRIGGER AS $$
DECLARE
  v_plane VARCHAR(16);
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;
  IF NEW."env"::text <> v_plane THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: Cannot write row with env=% into % database plane (table=%)',
      NEW."env", v_plane, TG_TABLE_NAME
      USING ERRCODE = 'P0001';
  END IF;
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

UPDATE "schema_versions" SET "version" = 51;

-- Sandbox control authorities: grant the dedicated sandbox:* keys to the system role baseline
-- and to existing staff users of those roles (new staff receive them from the role catalogue).
INSERT INTO "access_role_authorities" ("role_id", "authority_key")
SELECT role_id, unnest(authorities)
FROM (VALUES
    ('00000000-0000-4000-8000-0000000000a1'::uuid, ARRAY['sandbox:read','sandbox:write']::text[]),
    ('00000000-0000-4000-8000-0000000000a2'::uuid, ARRAY['sandbox:read','sandbox:write','sandbox:secrets','sandbox:global_reset']::text[])
) AS seed(role_id, authorities)
ON CONFLICT ("role_id", "authority_key") DO NOTHING;

UPDATE "users"
SET "authorities_map" = CASE
        WHEN jsonb_typeof("authorities_map") = 'array'
            THEN "authorities_map" || '["sandbox:read","sandbox:write"]'::jsonb
        ELSE '["sandbox:read","sandbox:write"]'::jsonb
    END,
    "denied_authorities" = CASE
        WHEN jsonb_typeof("denied_authorities") = 'array'
            THEN "denied_authorities" - ARRAY['sandbox:read','sandbox:write']::text[]
        ELSE '[]'::jsonb
    END,
    "updated_at" = now()
WHERE "role" = 'GATEWAY_ADMIN'
  AND "merchant_id" IS NULL
  AND NOT ("authorities_map" ? 'sandbox:read');

UPDATE "users"
SET "authorities_map" = CASE
        WHEN jsonb_typeof("authorities_map") = 'array'
            THEN "authorities_map" || '["sandbox:read","sandbox:write","sandbox:secrets","sandbox:global_reset"]'::jsonb
        ELSE '["sandbox:read","sandbox:write","sandbox:secrets","sandbox:global_reset"]'::jsonb
    END,
    "denied_authorities" = CASE
        WHEN jsonb_typeof("denied_authorities") = 'array'
            THEN "denied_authorities" - ARRAY['sandbox:read','sandbox:write','sandbox:secrets','sandbox:global_reset']::text[]
        ELSE '[]'::jsonb
    END,
    "updated_at" = now()
WHERE "role" = 'SECURITY_ADMIN'
  AND "merchant_id" IS NULL
  AND NOT ("authorities_map" ? 'sandbox:read');
