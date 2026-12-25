-- Add an UPDATE fast path to enforce_execution_plane_env_fence() when env is unchanged.
-- Fencing remains strictly unconditional (no session-settable GUC bypass or cache).
-- Schema stays 54.
CREATE OR REPLACE FUNCTION enforce_execution_plane_env_fence()
RETURNS TRIGGER AS $$
DECLARE
  v_plane VARCHAR(16);
BEGIN
  IF TG_OP = 'UPDATE' AND NEW."env" IS NOT DISTINCT FROM OLD."env" THEN
    RETURN NEW;
  END IF;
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
