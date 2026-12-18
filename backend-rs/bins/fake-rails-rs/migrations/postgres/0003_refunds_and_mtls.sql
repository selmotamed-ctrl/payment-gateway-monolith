-- Durable provider refund records and per-credential mTLS client certificate binding (schema v3).
--
-- `fake_refunds` persists one row per logical refund with a globally unique provider refund
-- reference. `(execution_plane, gateway_code, transaction_id, request_identity)` is the durable
-- idempotency key: a retry carrying the same `adjustment_id`/`Idempotency-Key` replays the stored
-- response and reference instead of moving money twice, including after a restart or after the
-- HTTP idempotency cache TTL has elapsed.
--
-- `fake_provider_credentials.client_certificate_sha256` pins the SHA-256 fingerprint of the
-- per-credential client certificate issued for MUTUAL_TLS providers. Private keys are returned
-- exactly once at issue/rotate time and are never stored by the emulator.

CREATE TABLE IF NOT EXISTS fake_refunds (
  id TEXT PRIMARY KEY,
  transaction_id TEXT NOT NULL REFERENCES fake_transactions(id) ON DELETE CASCADE,
  execution_plane TEXT NOT NULL CHECK (execution_plane IN ('SANDBOX','LIVE')),
  gateway_code TEXT NOT NULL,
  rail_code TEXT NOT NULL,
  our_reference TEXT NOT NULL,
  provider_reference TEXT NOT NULL,
  provider_refund_ref TEXT NOT NULL UNIQUE,
  request_identity TEXT NOT NULL,
  request_hash TEXT NOT NULL,
  amount_lyd NUMERIC(18,4) NOT NULL,
  currency TEXT NOT NULL DEFAULT 'LYD',
  status TEXT NOT NULL,
  response_status INTEGER NOT NULL,
  response_json TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE (execution_plane, gateway_code, transaction_id, request_identity)
);
CREATE INDEX IF NOT EXISTS idx_fake_refunds_tx
  ON fake_refunds(transaction_id, created_at ASC);
CREATE INDEX IF NOT EXISTS idx_fake_refunds_provider_reference
  ON fake_refunds(execution_plane, gateway_code, provider_reference);
CREATE INDEX IF NOT EXISTS idx_fake_refunds_ref
  ON fake_refunds(provider_refund_ref);

ALTER TABLE fake_provider_credentials
  ADD COLUMN IF NOT EXISTS client_certificate_sha256 TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_fake_provider_credentials_cert_fingerprint
  ON fake_provider_credentials(client_certificate_sha256)
  WHERE client_certificate_sha256 IS NOT NULL AND status <> 'REVOKED';
