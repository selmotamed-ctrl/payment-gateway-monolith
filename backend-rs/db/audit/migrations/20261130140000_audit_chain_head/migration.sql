-- Audit database, migration 3 (S-DB-14): O(1) audit-chain head.
--
-- Before this migration every insert into `audit_records` scanned the table for the last row
-- (`ORDER BY seq_no DESC LIMIT 1`) to derive `prev_hash`/`seq_no`. That scan is an index scan but
-- it grows with the audit history and it runs once per row. The chain head below stores the same
-- two facts in a single row: the trigger locks it `FOR UPDATE` (once per transaction, because a
-- row lock is held until commit), reads `seq_no`/`row_hash` from it, and updates it after the row
-- hash is computed. The hash formula and the append-only contract are unchanged.
--
-- `verify_audit_chain()` is untouched and still recomputes the nine-field SHA-256 of every row:
--
--   SELECT * FROM verify_audit_chain();       -- (valid, verified_count, first_broken_id)
--   SELECT * FROM verify_audit_chain_head();  -- (valid, head_seq, last_seq, head_hash, last_hash)
--
-- Both must return `valid = true`. `verify_audit_chain_head()` additionally proves the head row
-- matches the newest `audit_records` row, which is what makes the head trustworthy as the chain
-- tip.
--
-- Every statement is idempotent. Re-running the migration (for example with
-- `core-rs migrate audit deploy --reapply`) re-seeds the head from the table when the table is
-- ahead (an older deploy engine may still render the scanning trigger, see the README), replaces
-- the trigger function in place, and recreates the guard trigger. The migration holds
-- `audit_records` in SHARE ROW EXCLUSIVE (writers blocked, readers unaffected) and the seed
-- additionally takes `pg_advisory_xact_lock(994001)`, the lock every chain trigger invocation
-- holds, so no insert can interleave. The table lock is taken first on purpose: the reverse order
-- deadlocks against an insert that already holds ROW EXCLUSIVE and is waiting for the advisory
-- lock inside the trigger.
SET lock_timeout = '5s';
SET statement_timeout = '15min';

-- Serialize against live inserts *before* taking the chain advisory lock. An in-flight insert holds
-- ROW EXCLUSIVE on `audit_records` and then waits for `pg_advisory_xact_lock(994001)` inside the
-- chain trigger; requesting the trigger DDL lock while holding that advisory lock would deadlock
-- (we wait for its table lock, it waits for our advisory lock). SHARE ROW EXCLUSIVE conflicts with
-- ROW EXCLUSIVE (writers) but not with ACCESS SHARE (the anchor/verification readers), and once it
-- is granted every earlier insert has committed, so the seed below sees the real chain tip.
LOCK TABLE audit_records IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE IF NOT EXISTS audit_chain_head (
  id         SMALLINT    PRIMARY KEY,
  seq_no     BIGINT      NOT NULL,
  row_hash   TEXT        NOT NULL,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- A single-row table: the head is the chain tip, not per-shard state.
DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1
      FROM pg_catalog.pg_constraint
     WHERE conname = 'audit_chain_head_singleton'
       AND conrelid = 'audit_chain_head'::regclass
  ) THEN
    ALTER TABLE audit_chain_head
      ADD CONSTRAINT audit_chain_head_singleton CHECK (id = 1);
  END IF;
END $$;

-- The head row is mutable by design (UPDATE), but it must never disappear: a missing head is
-- indistinguishable from a truncated chain. The bootstrap branch in the trigger recreates it, and
-- this guard stops an accidental DELETE/TRUNCATE by the owner.
CREATE OR REPLACE FUNCTION forbid_audit_chain_head_mutation() RETURNS trigger AS $$
BEGIN
  RAISE EXCEPTION 'AUDIT_TAMPER_PROHIBITED: audit_chain_head is append-only';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_audit_chain_head_immutable ON audit_chain_head;
CREATE TRIGGER trg_audit_chain_head_immutable
  BEFORE DELETE OR TRUNCATE ON audit_chain_head
  FOR EACH STATEMENT EXECUTE FUNCTION forbid_audit_chain_head_mutation();

-- Bootstrap/adoption. Under the chain advisory lock, seed the head from the newest row, or from
-- the empty-chain sentinel (`seq_no = 0`, all-zero hash, exactly what the old trigger produced for
-- the first row). On a re-run the head only moves forward: the table is the truth, but a head that
-- is ahead of the visible rows (should not happen because the insert and the head update share a
-- transaction) is kept rather than rewound.
DO $$
DECLARE
  v_last_seq BIGINT;
  v_last_hash TEXT;
BEGIN
  PERFORM pg_advisory_xact_lock(994001);

  SELECT r.seq_no, r.row_hash::text
    INTO v_last_seq, v_last_hash
    FROM audit_records r
   ORDER BY r.seq_no DESC
   LIMIT 1;

  INSERT INTO audit_chain_head (id, seq_no, row_hash)
  VALUES (1, COALESCE(v_last_seq, 0), COALESCE(v_last_hash, repeat('0', 64)))
  ON CONFLICT (id) DO UPDATE
    SET seq_no = GREATEST(audit_chain_head.seq_no, EXCLUDED.seq_no),
        row_hash = CASE
                     WHEN EXCLUDED.seq_no >= audit_chain_head.seq_no THEN EXCLUDED.row_hash
                     ELSE audit_chain_head.row_hash
                   END,
        updated_at = CASE
                       WHEN EXCLUDED.seq_no > audit_chain_head.seq_no THEN now()
                       ELSE audit_chain_head.updated_at
                     END;
END $$;

-- The chain trigger, rewritten to read/update the head instead of scanning `audit_records`.
--
-- * `pg_advisory_xact_lock(994001)` is kept: it is the cross-node serialization point the old
--   trigger (and any node still running the old function) uses, and it makes the migration's
--   seed safe against concurrent inserts.
-- * `SELECT … FOR UPDATE` takes the head row lock. The lock is held until commit, so a batch
--   inserted in one transaction (the Rust shipper inserts up to 500 rows per transaction) takes it
--   once and the following rows re-read the already-locked row for free.
-- * The hash formula is byte-for-byte the one in migration 2 and
--   `deploy/provisioners/auditAndLogDbProvisioner.ts`: `prev_hash|id|created_at(UTC ms)|
--   actor_id|action|entity_type|entity_id|before_json|after_json`, SHA-256, lowercase hex.
CREATE OR REPLACE FUNCTION compute_audit_chain_hash_trg() RETURNS trigger AS $$
DECLARE
  v_prev_hash TEXT;
  v_head_seq BIGINT;
  v_next_seq BIGINT;
  v_canonical TEXT;
BEGIN
  PERFORM pg_advisory_xact_lock(994001);

  SELECT h.seq_no, h.row_hash
    INTO v_head_seq, v_prev_hash
    FROM audit_chain_head h
   WHERE h.id = 1
   FOR UPDATE;

  IF NOT FOUND THEN
    -- Adoption fallback: a database whose head was never seeded (or whose head row was removed).
    -- Derive it once under the advisory lock, insert it, then lock the row. The insert is guarded
    -- by ON CONFLICT so two sessions cannot both seed it.
    SELECT r.seq_no, r.row_hash::text
      INTO v_head_seq, v_prev_hash
      FROM audit_records r
     ORDER BY r.seq_no DESC
     LIMIT 1;
    v_head_seq := COALESCE(v_head_seq, 0);
    v_prev_hash := COALESCE(v_prev_hash, repeat('0', 64));

    INSERT INTO audit_chain_head (id, seq_no, row_hash)
    VALUES (1, v_head_seq, v_prev_hash)
    ON CONFLICT (id) DO NOTHING;

    SELECT h.seq_no, h.row_hash
      INTO v_head_seq, v_prev_hash
      FROM audit_chain_head h
     WHERE h.id = 1
     FOR UPDATE;
  END IF;

  -- Keep an explicitly supplied sequence only when it is the allowed next value (restore/import
  -- replay); otherwise reassign under the lock so `seq_no` order and hash order agree and stay
  -- gap-free. The identity default is evaluated before this BEFORE trigger runs, so its value is
  -- usually not the next chain position and is overridden.
  v_next_seq := v_head_seq + 1;
  IF NEW.seq_no IS DISTINCT FROM v_next_seq THEN
    NEW.seq_no := v_next_seq;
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

  UPDATE audit_chain_head
     SET seq_no = NEW.seq_no,
         row_hash = NEW.row_hash,
         updated_at = now()
   WHERE id = 1;

  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_audit_chain_compute ON audit_records;
CREATE TRIGGER trg_audit_chain_compute
  BEFORE INSERT ON audit_records
  FOR EACH ROW EXECUTE FUNCTION compute_audit_chain_hash_trg();

-- Head consistency probe for the two-machine gate, the backup drill and the restore tests.
-- `verify_audit_chain()` proves the row hashes; this proves the cached tip still matches them.
CREATE OR REPLACE FUNCTION verify_audit_chain_head()
RETURNS TABLE(
  valid BOOLEAN,
  head_seq BIGINT,
  last_seq BIGINT,
  head_hash TEXT,
  last_hash TEXT
) AS $$
DECLARE
  v_head_seq BIGINT;
  v_head_hash TEXT;
  v_last_seq BIGINT;
  v_last_hash TEXT;
BEGIN
  SELECT h.seq_no, h.row_hash
    INTO v_head_seq, v_head_hash
    FROM audit_chain_head h
   WHERE h.id = 1;

  SELECT r.seq_no, r.row_hash::text
    INTO v_last_seq, v_last_hash
    FROM audit_records r
   ORDER BY r.seq_no DESC
   LIMIT 1;

  v_head_seq := COALESCE(v_head_seq, 0);
  v_head_hash := COALESCE(v_head_hash, repeat('0', 64));
  v_last_seq := COALESCE(v_last_seq, 0);
  v_last_hash := COALESCE(v_last_hash, repeat('0', 64));

  RETURN QUERY SELECT
    (v_head_seq = v_last_seq AND v_head_hash = v_last_hash),
    v_head_seq,
    v_last_seq,
    v_head_hash,
    v_last_hash;
END;
$$ LANGUAGE plpgsql STABLE;

-- Maintenance helper: recompute the head from the table under the chain lock. Not needed by the
-- trigger (which keeps the head current), but it is the supported repair when an external DDL
-- renderer replaced the trigger function with the scanning variant and advanced the table without
-- touching the head. Returns the reseeded tip.
CREATE OR REPLACE FUNCTION reseed_audit_chain_head()
RETURNS TABLE(head_seq BIGINT, head_hash TEXT) AS $$
DECLARE
  v_last_seq BIGINT;
  v_last_hash TEXT;
BEGIN
  PERFORM pg_advisory_xact_lock(994001);

  SELECT r.seq_no, r.row_hash::text
    INTO v_last_seq, v_last_hash
    FROM audit_records r
   ORDER BY r.seq_no DESC
   LIMIT 1;

  v_last_seq := COALESCE(v_last_seq, 0);
  v_last_hash := COALESCE(v_last_hash, repeat('0', 64));

  UPDATE audit_chain_head
     SET seq_no = v_last_seq,
         row_hash = v_last_hash,
         updated_at = now()
   WHERE id = 1;

  RETURN QUERY SELECT v_last_seq, v_last_hash;
END;
$$ LANGUAGE plpgsql;

-- Least-privilege runtime writer: it must read the head and update it, because the trigger runs
-- with the invoker's privileges. DELETE/TRUNCATE are never granted (and are blocked by the guard
-- trigger above).
REVOKE DELETE, TRUNCATE ON audit_chain_head FROM PUBLIC;

DO $$
DECLARE
  v_role text := COALESCE(NULLIF(current_setting('pgw.audit_writer_role', true), ''), 'gw_audit_writer');
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = v_role) THEN
    RAISE NOTICE 'audit chain head: writer role % is missing; grants skipped', v_role;
    RETURN;
  END IF;
  EXECUTE format('GRANT SELECT, INSERT, UPDATE ON audit_chain_head TO %I', v_role);
EXCEPTION
  WHEN insufficient_privilege THEN
    RAISE NOTICE 'audit chain head: cannot grant to % (%)', v_role, SQLERRM;
END $$;
