-- pgw:no-transaction
-- ============================================================================
-- One open approval request per record (2026-12-09).
--
-- The approvals queue is a decision queue, not a log: a record can only have one
-- proposed change waiting for a checker. Several producers checked for an existing
-- request in application code, but check-then-insert races and missing checks on
-- some routes (notably USER activation, WORKER_CONTROL and BACKUP_POLICY) allowed
-- two makers to enqueue the same change. This migration:
--
--   1. expires older duplicates, keeping the newest open request per record;
--   2. expires activation requests for accounts that are already active;
--   3. installs the partial unique index that makes the invariant absolute.
--
-- No schema version bump: the version is the application contract (48); this is
-- an additive integrity index plus a cleanup of existing duplicate rows.
-- ============================================================================

SET lock_timeout = '5s';

-- A request that is already approved but still executing (the queued ADJUSTMENT path) is also
-- open: do not queue a second change for the same record behind it.
UPDATE approval_requests a
   SET state = 'EXPIRED'::"ApprovalState",
       rejection_reason = COALESCE(a.rejection_reason,
           'Superseded by an approved request that is executing'),
       updated_at = now()
 WHERE a.state IN ('PENDING_REVIEW', 'DRAFT')
   AND EXISTS (
       SELECT 1 FROM approval_requests approved
        WHERE approved.state = 'APPROVED'
          AND upper(approved.subject_type) = upper(a.subject_type)
          AND approved.subject_id = a.subject_id
   );

WITH ranked AS (
    SELECT id,
           row_number() OVER (
               PARTITION BY upper(subject_type), subject_id
               ORDER BY created_at DESC, id DESC
           ) AS rn
      FROM approval_requests
     WHERE state IN ('PENDING_REVIEW', 'DRAFT')
)
UPDATE approval_requests a
   SET state = 'EXPIRED'::"ApprovalState",
       rejection_reason = COALESCE(a.rejection_reason,
           'Superseded by a newer open approval request'),
       updated_at = now()
  FROM ranked r
 WHERE a.id = r.id
   AND r.rn > 1;

UPDATE approval_requests a
   SET state = 'EXPIRED'::"ApprovalState",
       rejection_reason = COALESCE(a.rejection_reason,
           'The staff account was already activated'),
       updated_at = now()
  FROM users u
 WHERE a.subject_type = 'USER'
   AND a.subject_id = u.id::text
   AND a.state IN ('PENDING_REVIEW', 'DRAFT')
   AND a.payload_diff_json ->> 'status' = 'ACTIVE'
   AND u.status = 'ACTIVE'::"UserStatus";

CREATE UNIQUE INDEX CONCURRENTLY approval_requests_one_open_subject_idx
    ON public.approval_requests (upper(subject_type), subject_id)
    WHERE state IN ('PENDING_REVIEW', 'DRAFT', 'APPROVED');

RESET lock_timeout;
