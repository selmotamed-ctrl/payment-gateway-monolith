-- pgw:no-transaction
-- D-27: execution-plane isolation for the object-storage control plane (schema 52).
--
-- Rows in storage_objects / storage_object_locks / storage_object_access_logs now carry the
-- execution plane that owns them. Existing rows are backfilled from the database's
-- system_execution_plane row (one control-plane database = one execution plane). Triggers keep
-- every new row bound to the database plane and the parent object's plane, and preserve the
-- existing append-only / invariant guards while allowing a held GC claim to be cleared on purge
-- (previously a PURGED row kept its claim token forever) and allowing the SANDBOX rebuild/reset
-- to purge retained-but-unheld objects on its own plane only.

SET lock_timeout = '5s';

DO $$
DECLARE
  v_plane VARCHAR(16);
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;
  -- Use the database plane as the temporary default so concurrent inserts during this
  -- no-transaction migration never get a wrong-plane value (and SANDBOX is never stamped LIVE).
  EXECUTE format(
    'ALTER TABLE "storage_objects" ADD COLUMN IF NOT EXISTS "execution_plane" VARCHAR(16) NOT NULL DEFAULT %L',
    v_plane
  );
  EXECUTE format(
    'ALTER TABLE "storage_object_locks" ADD COLUMN IF NOT EXISTS "execution_plane" VARCHAR(16) NOT NULL DEFAULT %L',
    v_plane
  );
  EXECUTE format(
    'ALTER TABLE "storage_object_access_logs" ADD COLUMN IF NOT EXISTS "execution_plane" VARCHAR(16) NOT NULL DEFAULT %L',
    v_plane
  );
END $$;

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
     WHERE conname = 'storage_objects_execution_plane_check'
  ) THEN
    ALTER TABLE "storage_objects"
      ADD CONSTRAINT "storage_objects_execution_plane_check"
      CHECK ("execution_plane" IN ('LIVE', 'SANDBOX'));
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
     WHERE conname = 'storage_object_locks_execution_plane_check'
  ) THEN
    ALTER TABLE "storage_object_locks"
      ADD CONSTRAINT "storage_object_locks_execution_plane_check"
      CHECK ("execution_plane" IN ('LIVE', 'SANDBOX'));
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
     WHERE conname = 'storage_object_access_logs_execution_plane_check'
  ) THEN
    ALTER TABLE "storage_object_access_logs"
      ADD CONSTRAINT "storage_object_access_logs_execution_plane_check"
      CHECK ("execution_plane" IN ('LIVE', 'SANDBOX'));
  END IF;
END $$;

-- Backfill from the database's execution plane. This is the authoritative plane stamp for the
-- existing control DB; rows written before the column existed belong to that plane.
DO $$
DECLARE
  v_plane VARCHAR(16);
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;

  UPDATE "storage_objects"
     SET "execution_plane" = v_plane
   WHERE "execution_plane" IS DISTINCT FROM v_plane;

  UPDATE "storage_object_locks" l
     SET "execution_plane" = o."execution_plane"
    FROM "storage_objects" o
   WHERE o."id" = l."object_id"
     AND l."execution_plane" IS DISTINCT FROM o."execution_plane";

  -- storage_object_access_logs is append-only during normal operation; temporarily disable its
  -- append-only trigger inside this DO block so the initial plane backfill can stamp existing rows.
  -- The trigger is re-enabled on both success and failure paths.
  IF EXISTS (
    SELECT 1 FROM pg_trigger
     WHERE tgname = 'storage_object_access_logs_append_only_trg'
       AND tgrelid = 'storage_object_access_logs'::regclass
  ) THEN
    EXECUTE 'ALTER TABLE "storage_object_access_logs" DISABLE TRIGGER "storage_object_access_logs_append_only_trg"';
    BEGIN
      UPDATE "storage_object_access_logs" a
         SET "execution_plane" = o."execution_plane"
        FROM "storage_objects" o
       WHERE o."id" = a."object_id"
         AND a."execution_plane" IS DISTINCT FROM o."execution_plane";
    EXCEPTION WHEN OTHERS THEN
      EXECUTE 'ALTER TABLE "storage_object_access_logs" ENABLE TRIGGER "storage_object_access_logs_append_only_trg"';
      RAISE;
    END;
    EXECUTE 'ALTER TABLE "storage_object_access_logs" ENABLE TRIGGER "storage_object_access_logs_append_only_trg"';
  ELSE
    UPDATE "storage_object_access_logs" a
       SET "execution_plane" = o."execution_plane"
      FROM "storage_objects" o
     WHERE o."id" = a."object_id"
       AND a."execution_plane" IS DISTINCT FROM o."execution_plane";
  END IF;

  IF EXISTS (
    SELECT 1 FROM "storage_objects" WHERE "execution_plane" IS DISTINCT FROM v_plane
  ) THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: storage_objects rows could not be bound to plane %', v_plane
      USING ERRCODE = 'P0001';
  END IF;
END $$;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "idx_storage_objects_plane_status_created"
  ON "storage_objects" ("execution_plane", "status", "created_at");
CREATE INDEX CONCURRENTLY IF NOT EXISTS "idx_storage_objects_plane_ns_status"
  ON "storage_objects" ("execution_plane", "namespace", "status");
CREATE INDEX CONCURRENTLY IF NOT EXISTS "idx_storage_object_locks_plane_active"
  ON "storage_object_locks" ("execution_plane", "object_id")
  WHERE "released_at" IS NULL;
CREATE INDEX CONCURRENTLY IF NOT EXISTS "idx_storage_access_logs_plane_time"
  ON "storage_object_access_logs" ("execution_plane", "occurred_at" DESC);

-- storage_objects inserts must carry the database plane (or default to it); UPDATEs cannot move a
-- row between planes.
CREATE OR REPLACE FUNCTION guard_storage_object_plane()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  v_plane VARCHAR(16);
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;
  IF TG_OP = 'INSERT' THEN
    IF NEW."execution_plane" IS NULL OR btrim(NEW."execution_plane") = '' THEN
      NEW."execution_plane" := v_plane;
    END IF;
    IF NEW."execution_plane" <> v_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: storage_objects.execution_plane=% must equal database plane %',
        NEW."execution_plane", v_plane
        USING ERRCODE = 'P0001';
    END IF;
  ELSIF NEW."execution_plane" IS DISTINCT FROM OLD."execution_plane" THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_IMMUTABLE_FIELD: cannot change execution_plane of object_id=%', OLD."id"
      USING ERRCODE = '23514';
  END IF;
  RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS "trg_storage_objects_plane_fence" ON "storage_objects";
CREATE TRIGGER "trg_storage_objects_plane_fence"
BEFORE INSERT OR UPDATE ON "storage_objects"
FOR EACH ROW EXECUTE FUNCTION guard_storage_object_plane();

-- Locks inherit the parent object's plane and must never cross planes.
CREATE OR REPLACE FUNCTION guard_storage_lock_plane()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  v_plane VARCHAR(16);
  v_object_plane VARCHAR(16);
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;
  SELECT "execution_plane" INTO v_object_plane FROM "storage_objects" WHERE "id" = NEW."object_id";
  IF v_object_plane IS NULL THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_NOT_FOUND: storage_object_locks object_id=% does not exist', NEW."object_id"
      USING ERRCODE = '23503';
  END IF;
  IF TG_OP = 'INSERT' THEN
    IF NEW."execution_plane" IS NULL OR btrim(NEW."execution_plane") = '' THEN
      NEW."execution_plane" := v_object_plane;
    END IF;
    IF NEW."execution_plane" <> v_plane OR NEW."execution_plane" <> v_object_plane THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: storage_object_locks.execution_plane=% must equal database/object plane %/%',
        NEW."execution_plane", v_plane, v_object_plane
        USING ERRCODE = 'P0001';
    END IF;
  ELSIF NEW."execution_plane" IS DISTINCT FROM OLD."execution_plane" THEN
    RAISE EXCEPTION 'STORAGE_LOCK_IMMUTABLE_IDENTITY: cannot change execution_plane of lock_id=%', OLD."id"
      USING ERRCODE = '23514';
  END IF;
  RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS "trg_storage_object_locks_plane_fence" ON "storage_object_locks";
CREATE TRIGGER "trg_storage_object_locks_plane_fence"
BEFORE INSERT OR UPDATE ON "storage_object_locks"
FOR EACH ROW EXECUTE FUNCTION guard_storage_lock_plane();

-- Access logs inherit the parent object's plane.
CREATE OR REPLACE FUNCTION guard_storage_access_log_plane()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  v_plane VARCHAR(16);
  v_object_plane VARCHAR(16);
BEGIN
  SELECT "plane" INTO v_plane FROM "system_execution_plane" WHERE "id" = 1;
  IF v_plane IS NULL THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
      USING ERRCODE = 'P0001';
  END IF;
  SELECT "execution_plane" INTO v_object_plane FROM "storage_objects" WHERE "id" = NEW."object_id";
  IF v_object_plane IS NULL THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_NOT_FOUND: storage_object_access_logs object_id=% does not exist', NEW."object_id"
      USING ERRCODE = '23503';
  END IF;
  IF NEW."execution_plane" IS NULL OR btrim(NEW."execution_plane") = '' THEN
    NEW."execution_plane" := v_object_plane;
  END IF;
  IF NEW."execution_plane" <> v_plane OR NEW."execution_plane" <> v_object_plane THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: storage_object_access_logs.execution_plane=% must equal database/object plane %/%',
      NEW."execution_plane", v_plane, v_object_plane
      USING ERRCODE = 'P0001';
  END IF;
  RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS "trg_storage_access_logs_plane_fence" ON "storage_object_access_logs";
CREATE TRIGGER "trg_storage_access_logs_plane_fence"
BEFORE INSERT ON "storage_object_access_logs"
FOR EACH ROW EXECUTE FUNCTION guard_storage_access_log_plane();

-- Replace the object invariant trigger with the plane-aware version and the corrected GC claim
-- lifecycle:
--   * execution_plane is immutable;
--   * a PURGED transition requires that a claim was held (OLD.gc_claim_token IS NOT NULL), but the
--     same statement may clear the claim token (so claims no longer stick forever);
--   * SANDBOX rebuild/reset may purge unheld, non-legal-hold objects before their retention date;
--     LIVE keeps the existing retention guard.
CREATE OR REPLACE FUNCTION enforce_storage_object_invariants()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
  v_active_locks INTEGER;
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_DELETE_FORBIDDEN: storage_objects rows cannot be deleted (object_id=%). Transition to PURGED instead.', OLD.id
      USING ERRCODE = '23503';
  END IF;

  IF NEW.id != OLD.id
     OR NEW.namespace != OLD.namespace
     OR NEW.storage_key != OLD.storage_key
     OR NEW.sha256_hex != OLD.sha256_hex
     OR NEW.byte_size != OLD.byte_size
     OR NEW.chunk_size_bytes != OLD.chunk_size_bytes
     OR NEW.chunk_count != OLD.chunk_count
     OR NEW.stream_nonce_prefix != OLD.stream_nonce_prefix
     OR NEW.owner_merchant_id IS DISTINCT FROM OLD.owner_merchant_id
     OR NEW.uploaded_by_actor_type != OLD.uploaded_by_actor_type
     OR NEW.uploaded_by_actor_id != OLD.uploaded_by_actor_id
     OR NEW.required_authority != OLD.required_authority
     OR NEW.confidentiality_tier != OLD.confidentiality_tier
     OR NEW.detected_mime_type != OLD.detected_mime_type
     OR NEW.execution_plane IS DISTINCT FROM OLD.execution_plane THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_IMMUTABLE_FIELD: cannot mutate identity, authority, tenant or plane context of object_id=%', OLD.id
      USING ERRCODE = '23514';
  END IF;

  IF OLD.retain_until IS NOT NULL AND (NEW.retain_until IS NULL OR NEW.retain_until < OLD.retain_until) THEN
    RAISE EXCEPTION 'STORAGE_OBJECT_RETENTION_SHORTEN_FORBIDDEN: cannot shorten retain_until from % to % on object_id=%',
      OLD.retain_until, NEW.retain_until, OLD.id
      USING ERRCODE = '23514';
  END IF;

  IF NEW.status IS DISTINCT FROM OLD.status THEN
    IF NOT (
      (OLD.status = 'STAGING' AND NEW.status IN ('QUARANTINE_PENDING_AV', 'QUARANTINE_REJECTED', 'ACTIVE', 'PURGED'))
      OR (OLD.status = 'QUARANTINE_PENDING_AV' AND NEW.status IN ('ACTIVE', 'QUARANTINE_REJECTED', 'PURGED'))
      OR (OLD.status = 'QUARANTINE_REJECTED' AND NEW.status = 'PURGED')
      OR (OLD.status = 'ACTIVE' AND NEW.status IN ('QUARANTINE_REJECTED', 'PURGED'))
    ) THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_STATUS_TRANSITION_FORBIDDEN: object_id=% cannot move from % to %',
        OLD.id, OLD.status, NEW.status
        USING ERRCODE = '23514';
    END IF;
  END IF;

  -- A claim is the only path that may move a blob. It is taken while the row
  -- is still readable and is cleared if the filesystem move fails.
  IF NEW.gc_claim_token IS NOT NULL
     AND (OLD.gc_claim_token IS NULL OR NEW.gc_claim_token <> OLD.gc_claim_token) THEN
    IF NEW.status NOT IN ('STAGING', 'QUARANTINE_PENDING_AV', 'QUARANTINE_REJECTED', 'ACTIVE') THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_GC_CLAIM_FORBIDDEN: object_id=% is in status %', OLD.id, NEW.status
        USING ERRCODE = '23514';
    END IF;
    IF NEW.legal_hold = TRUE OR OLD.legal_hold = TRUE THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LEGAL_HOLD_ACTIVE: cannot claim held object_id=%', OLD.id
        USING ERRCODE = '23503';
    END IF;
    SELECT COUNT(*) INTO v_active_locks
      FROM "storage_object_locks"
     WHERE "object_id" = OLD.id
       AND "released_at" IS NULL;
    IF v_active_locks > 0 THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LOCKED: cannot claim object_id=% while % active lock(s) exist',
        OLD.id, v_active_locks
        USING ERRCODE = '23503';
    END IF;
    IF OLD.execution_plane <> 'SANDBOX' AND OLD.retain_until IS NOT NULL AND OLD.retain_until > NOW() THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_RETENTION_ACTIVE: cannot claim object_id=% before retain_until=%',
        OLD.id, OLD.retain_until
        USING ERRCODE = '23503';
    END IF;
  END IF;

  IF NEW.status = 'PURGED' AND OLD.status IS DISTINCT FROM 'PURGED' THEN
    IF NEW.legal_hold = TRUE OR OLD.legal_hold = TRUE THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LEGAL_HOLD_ACTIVE: cannot purge held object_id=%', OLD.id
        USING ERRCODE = '23503';
    END IF;
    SELECT COUNT(*) INTO v_active_locks
      FROM "storage_object_locks"
     WHERE "object_id" = OLD.id
       AND "released_at" IS NULL;
    IF v_active_locks > 0 THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LOCKED: cannot transition object_id=% to PURGED while % active lock(s) exist',
        OLD.id, v_active_locks
        USING ERRCODE = '23503';
    END IF;
    IF OLD.execution_plane <> 'SANDBOX' AND OLD.retain_until IS NOT NULL AND OLD.retain_until > NOW() THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_RETENTION_ACTIVE: cannot purge object_id=% before retain_until=%',
        OLD.id, OLD.retain_until
        USING ERRCODE = '23503';
    END IF;
    IF OLD.gc_claim_token IS NULL
       OR (NEW.gc_claim_token IS NOT NULL AND NEW.gc_claim_token <> OLD.gc_claim_token) THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_GC_CLAIM_REQUIRED: object_id=% must be claimed before it is purged', OLD.id
        USING ERRCODE = '23514';
    END IF;
  END IF;

  IF NEW.status = 'QUARANTINE_REJECTED' AND OLD.status != NEW.status THEN
    IF NEW.legal_hold = TRUE OR OLD.legal_hold = TRUE THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LEGAL_HOLD_ACTIVE: cannot reject held object_id=%', OLD.id
        USING ERRCODE = '23503';
    END IF;
    SELECT COUNT(*) INTO v_active_locks
      FROM "storage_object_locks"
     WHERE "object_id" = OLD.id
       AND "released_at" IS NULL;
    IF v_active_locks > 0 THEN
      RAISE EXCEPTION 'STORAGE_OBJECT_LOCKED: cannot reject object_id=% while % active lock(s) exist',
        OLD.id, v_active_locks
        USING ERRCODE = '23503';
    END IF;
  END IF;

  RETURN NEW;
END;
$$;

-- Drop the temporary defaults only after all BEFORE INSERT plane-fence triggers exist: from then on
-- the triggers fill an omitted execution_plane from the database/object plane (a hard default
-- 'LIVE' would otherwise break inserts on a SANDBOX database).
ALTER TABLE "storage_objects" ALTER COLUMN "execution_plane" DROP DEFAULT;
ALTER TABLE "storage_object_locks" ALTER COLUMN "execution_plane" DROP DEFAULT;
ALTER TABLE "storage_object_access_logs" ALTER COLUMN "execution_plane" DROP DEFAULT;

UPDATE "schema_versions" SET "version" = 52 WHERE "id" = 1;
