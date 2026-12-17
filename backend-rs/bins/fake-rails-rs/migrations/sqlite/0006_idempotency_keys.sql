CREATE TABLE IF NOT EXISTS fake_idempotency_keys (
  id TEXT PRIMARY KEY,
  scope TEXT NOT NULL,
  provider TEXT,
  endpoint TEXT NOT NULL,
  gateway_code TEXT,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX',
  idempotency_key TEXT NOT NULL,
  request_hash TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'IN_PROGRESS',
  response_status INTEGER,
  response_content_type TEXT,
  response_headers_json TEXT,
  response_body_base64 TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  expires_at TEXT NOT NULL,
  UNIQUE(scope, endpoint, idempotency_key, execution_plane)
);
CREATE INDEX IF NOT EXISTS idx_idempotency_expires ON fake_idempotency_keys(expires_at);
