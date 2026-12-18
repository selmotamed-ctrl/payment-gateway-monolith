-- Fake Rails standalone engine — PostgreSQL schema migration v2.
-- Revocable tester portal sessions (JWT jti bound to a persisted session row with role, optional
-- plane/merchant scope, CSRF token and revocation) and durable login attempt buckets so account /
-- IP lockout survives process restarts and is shared across instances.
-- Forward-only; timestamps are epoch milliseconds (BIGINT) for direct comparisons.

CREATE TABLE IF NOT EXISTS fake_portal_sessions (
  jti TEXT PRIMARY KEY,
  username TEXT NOT NULL,
  role TEXT NOT NULL CHECK (role IN ('FAKE_RAILS_ADMIN','FAKE_RAILS_TESTER')),
  execution_plane_scope TEXT CHECK (execution_plane_scope IS NULL OR execution_plane_scope IN ('SANDBOX','LIVE')),
  merchant_scope TEXT,
  csrf_token TEXT NOT NULL,
  legacy_admin INTEGER NOT NULL DEFAULT 0,
  created_at BIGINT NOT NULL,
  expires_at BIGINT NOT NULL,
  revoked_at BIGINT
);
CREATE INDEX IF NOT EXISTS idx_fake_portal_sessions_username
  ON fake_portal_sessions(username);
CREATE INDEX IF NOT EXISTS idx_fake_portal_sessions_expires
  ON fake_portal_sessions(expires_at);

CREATE TABLE IF NOT EXISTS fake_portal_login_attempts (
  id TEXT PRIMARY KEY,
  bucket TEXT NOT NULL,
  attempted_at BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fake_portal_login_attempts_bucket
  ON fake_portal_login_attempts(bucket, attempted_at);
