-- pgw:no-transaction
-- Replace payment_attempts_ledger_entry_id_key with a partial unique index so updating
-- ledger_entry_id during finalize under FOR NO KEY UPDATE no longer blocks concurrent
-- FOR KEY SHARE checks (V4).
-- Schema stays 54.
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_ledger_entry_id_key_new";
CREATE UNIQUE INDEX CONCURRENTLY "payment_attempts_ledger_entry_id_key_new"
  ON "payment_attempts" ("ledger_entry_id")
  WHERE "ledger_entry_id" IS NOT NULL;

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_ledger_entry_id_key";
ALTER INDEX "payment_attempts_ledger_entry_id_key_new"
  RENAME TO "payment_attempts_ledger_entry_id_key";

RESET lock_timeout;
