-- Audit database, migration 2 of 2 (P10-T02).
--
-- The hash chain and the immutability guard, moved verbatim from
-- `deploy/provisioners/auditAndLogDbProvisioner.ts` (`AUDIT_DB_BASE`). Kept in its own migration
-- because it is the integrity contract of the database, not its schema; an adopted audit database
-- gets both objects recreated (idempotent) and the checksum history proves it.
--
-- The chain: every insert takes the transaction advisory lock 994001, reassigns `seq_no` from the
-- previous row (gap-free: a gap is how a deleted audit row becomes detectable) and computes
-- `row_hash` over the canonical `prev_hash|id|created_at|actor_id|action|entity_type|entity_id|
-- before_json|after_json`. `verify_audit_chain()` recomputes it row by row.
SET lock_timeout = '5s';
SET statement_timeout = '15min';

-- Multi-node hash-chain serialization. Every core node inserts through this trigger, so the chain
-- stays linear even when many AuditShipperWorkers append concurrently across HOST_A and HOST_B.
CREATE OR REPLACE FUNCTION compute_audit_chain_hash_trg() RETURNS trigger AS $$
DECLARE
  v_prev_hash CHAR(64);
  v_prev_seq BIGINT;
  v_canonical TEXT;
BEGIN
  PERFORM pg_advisory_xact_lock(994001);

  -- The identity default is evaluated before this BEFORE trigger runs, so concurrent inserts can
  -- receive seq_no values in the opposite order from the advisory lock. Reassign under the lock so
  -- seq_no and hash order agree. Derive it from the previous row rather than calling nextval()
  -- again: a second nextval() burns two sequence values per insert and leaves gaps, and a gap-free
  -- seq_no is what makes a deleted audit row detectable.
  SELECT seq_no, row_hash INTO v_prev_seq, v_prev_hash
  FROM audit_records
  ORDER BY seq_no DESC
  LIMIT 1;
  NEW.seq_no := COALESCE(v_prev_seq, 0) + 1;

  IF v_prev_hash IS NULL THEN
    v_prev_hash := repeat('0', 64);
  END IF;

  NEW.prev_hash := v_prev_hash;
  v_canonical := concat_ws(
    '|',
    NEW.prev_hash,
    NEW.id::text,
    to_char(NEW.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
    NEW.actor_id::text,
    NEW.action,
    NEW.entity_type,
    NEW.entity_id,
    NEW.before_json::text,
    NEW.after_json::text
  );
  NEW.row_hash := encode(digest(v_canonical, 'sha256'), 'hex');
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_audit_chain_compute ON audit_records;
CREATE TRIGGER trg_audit_chain_compute
  BEFORE INSERT ON audit_records
  FOR EACH ROW EXECUTE FUNCTION compute_audit_chain_hash_trg();

-- Verification helper used by the two-machine gate and the backup drill.
CREATE OR REPLACE FUNCTION verify_audit_chain()
RETURNS TABLE(valid BOOLEAN, verified_count BIGINT, first_broken_id UUID) AS $$
DECLARE
  r RECORD;
  previous CHAR(64) := repeat('0', 64);
  expected TEXT;
  verified BIGINT := 0;
BEGIN
  FOR r IN SELECT * FROM audit_records ORDER BY seq_no ASC LOOP
    expected := encode(digest(concat_ws(
      '|', previous, r.id::text,
      to_char(r.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
      r.actor_id::text, r.action, r.entity_type, r.entity_id,
      r.before_json::text, r.after_json::text
    ), 'sha256'), 'hex');
    IF r.prev_hash <> previous OR r.row_hash <> expected THEN
      RETURN QUERY SELECT false, verified, r.id;
      RETURN;
    END IF;
    previous := r.row_hash;
    verified := verified + 1;
  END LOOP;
  RETURN QUERY SELECT true, verified, NULL::uuid;
END;
$$ LANGUAGE plpgsql;

-- Immutability trigger: forbid UPDATE and DELETE even by the table owner. A superuser that really
-- has to repair the table must disable the trigger explicitly, which is itself audited outside this
-- database.
CREATE OR REPLACE FUNCTION forbid_audit_mutation() RETURNS trigger AS $$
BEGIN
  RAISE EXCEPTION 'AUDIT_TAMPER_PROHIBITED: audit_records is strictly append-only';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_audit_immutable ON audit_records;
CREATE TRIGGER trg_audit_immutable
  BEFORE UPDATE OR DELETE OR TRUNCATE ON audit_records
  FOR EACH STATEMENT EXECUTE FUNCTION forbid_audit_mutation();

-- Least-privilege runtime privileges: the writer appends and reads, nothing else. `REVOKE` alone is
-- ineffective against the owner, which is why the trigger above exists.
DO $$
DECLARE
  v_role text := COALESCE(NULLIF(current_setting('pgw.audit_writer_role', true), ''), 'gw_audit_writer');
BEGIN
  IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = v_role) THEN
    EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE ON audit_records FROM %I', v_role);
  END IF;
EXCEPTION
  WHEN insufficient_privilege THEN
    RAISE NOTICE 'audit integrity: cannot revoke write privileges from % (%)', v_role, SQLERRM;
END $$;
