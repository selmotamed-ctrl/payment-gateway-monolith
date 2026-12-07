-- Round 4: Short-circuit enforce_execution_plane_env_fence() when env is unchanged
-- on UPDATE (eliminating ~125k+ trigger lookups) and cache plane in transaction-local
-- GUC on INSERT, while preserving app.plane_fence_strict semantics.
CREATE OR REPLACE FUNCTION public."enforce_execution_plane_env_fence"()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
  v_plane VARCHAR(16);
  v_strict BOOLEAN;
BEGIN
  IF TG_OP = 'UPDATE' AND NEW."env" IS NOT DISTINCT FROM OLD."env" THEN
    RETURN NEW;
  END IF;

  v_plane := current_setting('pgw.exec_plane', true);
  IF v_plane IS NULL OR v_plane = '' THEN
    SELECT "plane" INTO v_plane
      FROM public."system_execution_plane"
     WHERE "id" = 1;
    IF v_plane IS NULL THEN
      RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: system_execution_plane row is missing'
        USING ERRCODE = 'P0001';
    END IF;
    PERFORM set_config('pgw.exec_plane', v_plane, true);
  END IF;

  v_strict := v_plane = 'SANDBOX'
    OR LOWER(COALESCE(current_setting('app.plane_fence_strict', true), 'false')) IN ('1', 'true', 'yes', 'on');

  IF v_strict AND NEW."env"::text <> v_plane THEN
    RAISE EXCEPTION 'SANDBOX_FENCE_VIOLATION: Cannot write row with env=% into % database plane (table=%)',
      NEW."env", v_plane, TG_TABLE_NAME
      USING ERRCODE = 'P0001';
  END IF;

  RETURN NEW;
END;
$$;
