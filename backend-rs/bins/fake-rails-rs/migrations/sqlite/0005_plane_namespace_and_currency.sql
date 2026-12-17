-- Execution-plane namespace columns and per-plane scenario/pool keys, plus additive currency
-- columns used by clearing/statements. The Rust migration runner adds the columns idempotently
-- before executing the table rebuilds below so legacy databases upgrade cleanly.
CREATE TABLE IF NOT EXISTS fake_rail_scenarios_plane_v2 (
  rail_code TEXT NOT NULL,
  gateway_code TEXT NOT NULL,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX',
  config_json TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  PRIMARY KEY (rail_code, execution_plane)
);
INSERT OR IGNORE INTO fake_rail_scenarios_plane_v2 (rail_code, gateway_code, execution_plane, config_json, updated_at)
  SELECT rail_code, gateway_code, COALESCE(execution_plane, 'SANDBOX'), config_json, updated_at
  FROM fake_rail_scenarios;
DROP TABLE fake_rail_scenarios;
ALTER TABLE fake_rail_scenarios_plane_v2 RENAME TO fake_rail_scenarios;
CREATE INDEX IF NOT EXISTS idx_rail_scenarios_plane ON fake_rail_scenarios(execution_plane, rail_code);

CREATE TABLE IF NOT EXISTS fake_merchant_clearing_pools_plane_v2 (
  id TEXT PRIMARY KEY,
  gateway_code TEXT NOT NULL,
  rail_code TEXT NOT NULL,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX',
  currency TEXT NOT NULL DEFAULT 'LYD',
  pending_settlement_lyd TEXT NOT NULL DEFAULT '0.0000',
  settled_lyd TEXT NOT NULL DEFAULT '0.0000',
  accumulated_gateway_fee_lyd TEXT NOT NULL DEFAULT '0.0000',
  tx_count INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL,
  UNIQUE(gateway_code, rail_code, execution_plane, currency)
);
INSERT OR IGNORE INTO fake_merchant_clearing_pools_plane_v2 (
  id, gateway_code, rail_code, execution_plane, currency, pending_settlement_lyd, settled_lyd,
  accumulated_gateway_fee_lyd, tx_count, updated_at)
  SELECT id, gateway_code, rail_code, COALESCE(execution_plane, 'SANDBOX'), COALESCE(currency, 'LYD'),
         pending_settlement_lyd, settled_lyd, accumulated_gateway_fee_lyd, tx_count, updated_at
  FROM fake_merchant_clearing_pools;
DROP TABLE fake_merchant_clearing_pools;
ALTER TABLE fake_merchant_clearing_pools_plane_v2 RENAME TO fake_merchant_clearing_pools;
CREATE INDEX IF NOT EXISTS idx_clearing_pools_plane ON fake_merchant_clearing_pools(execution_plane, gateway_code, rail_code);

DROP INDEX IF EXISTS idx_fake_accounts_global_identifier;
DROP INDEX IF EXISTS idx_fake_accounts_merchant_identifier;
CREATE UNIQUE INDEX IF NOT EXISTS idx_fake_accounts_global_identifier
  ON fake_accounts(rail_code, identifier, execution_plane) WHERE merchant_id IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_fake_accounts_merchant_identifier
  ON fake_accounts(rail_code, identifier, merchant_id, execution_plane) WHERE merchant_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_fake_accounts_plane ON fake_accounts(execution_plane, rail_code, status);
CREATE INDEX IF NOT EXISTS idx_fake_tx_plane ON fake_transactions(execution_plane, gateway_code, our_reference);
CREATE INDEX IF NOT EXISTS idx_fake_account_resets_plane ON fake_account_resets(execution_plane, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_fake_webhooks_plane ON fake_webhook_deliveries(execution_plane, state, scheduled_for);
CREATE INDEX IF NOT EXISTS idx_fake_statements_plane ON fake_statements(execution_plane, created_at DESC);
