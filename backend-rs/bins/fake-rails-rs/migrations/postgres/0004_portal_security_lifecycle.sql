-- Portal session lifecycle, config-fingerprint invalidation and shared single-use tokens (schema v4).

ALTER TABLE fake_portal_sessions
  ADD COLUMN IF NOT EXISTS last_seen_at BIGINT,
  ADD COLUMN IF NOT EXISTS user_fingerprint TEXT;
UPDATE fake_portal_sessions SET last_seen_at = created_at WHERE last_seen_at IS NULL;
ALTER TABLE fake_portal_sessions ALTER COLUMN last_seen_at SET NOT NULL;
CREATE INDEX IF NOT EXISTS idx_fake_portal_sessions_expires_jti
  ON fake_portal_sessions(expires_at, jti);
CREATE INDEX IF NOT EXISTS idx_fake_portal_sessions_username_live
  ON fake_portal_sessions(username, revoked_at, expires_at);

CREATE TABLE IF NOT EXISTS fake_hosted_action_uses (
  jti TEXT PRIMARY KEY,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX' CHECK (execution_plane IN ('SANDBOX','LIVE')),
  expires_at BIGINT NOT NULL,
  created_at BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fake_hosted_action_uses_expires
  ON fake_hosted_action_uses(expires_at);

CREATE TABLE IF NOT EXISTS fake_sse_ticket_uses (
  jti TEXT PRIMARY KEY,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX' CHECK (execution_plane IN ('SANDBOX','LIVE')),
  username TEXT NOT NULL,
  merchant_scope TEXT,
  expires_at BIGINT NOT NULL,
  created_at BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fake_sse_ticket_uses_expires
  ON fake_sse_ticket_uses(expires_at);
