-- Standalone provider credential domain (hashed secrets, plane/merchant scoped, rotatable).
CREATE TABLE IF NOT EXISTS fake_provider_credentials (
  id TEXT PRIMARY KEY,
  provider TEXT NOT NULL,
  merchant_id TEXT,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX',
  label TEXT,
  key_id TEXT NOT NULL UNIQUE,
  scheme TEXT NOT NULL DEFAULT 'API_KEY',
  secret_hash TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'ACTIVE',
  expires_at TEXT,
  rotated_from TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  revoked_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_provider_credentials_scope
  ON fake_provider_credentials(provider, execution_plane, status);
CREATE INDEX IF NOT EXISTS idx_provider_credentials_merchant
  ON fake_provider_credentials(merchant_id, execution_plane);
