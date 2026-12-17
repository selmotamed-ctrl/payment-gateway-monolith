CREATE INDEX IF NOT EXISTS idx_fake_tx_our_ref ON fake_transactions(gateway_code, our_reference);

CREATE INDEX IF NOT EXISTS idx_fake_tx_created ON fake_transactions(created_at DESC);

CREATE INDEX IF NOT EXISTS idx_fake_tx_status ON fake_transactions(rail_code, status);

CREATE INDEX IF NOT EXISTS idx_fake_tx_provider ON fake_transactions(provider_reference);

CREATE INDEX IF NOT EXISTS idx_fake_tx_network ON fake_transactions(gateway_code, network_reference);

CREATE INDEX IF NOT EXISTS idx_fake_tx_pending_created
  ON fake_transactions(created_at)
  WHERE status IN ('AWAITING_ACTION','INITIATED') AND is_seeded_historical = 0;

CREATE INDEX IF NOT EXISTS idx_fake_events_tx ON fake_step_events(transaction_id, created_at ASC);

CREATE INDEX IF NOT EXISTS idx_fake_events_created ON fake_step_events(created_at DESC);

CREATE INDEX IF NOT EXISTS idx_fake_webhooks_tx ON fake_webhook_deliveries(transaction_id, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_fake_webhooks_state ON fake_webhook_deliveries(state, scheduled_for);

CREATE UNIQUE INDEX IF NOT EXISTS idx_fake_accounts_global_identifier
  ON fake_accounts(rail_code, identifier) WHERE merchant_id IS NULL;

CREATE UNIQUE INDEX IF NOT EXISTS idx_fake_accounts_merchant_identifier
  ON fake_accounts(rail_code, identifier, merchant_id) WHERE merchant_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_fake_accounts_rail ON fake_accounts(rail_code, status);

CREATE INDEX IF NOT EXISTS idx_fake_accounts_gateway ON fake_accounts(gateway_code);

CREATE INDEX IF NOT EXISTS idx_fake_accounts_merchant ON fake_accounts(merchant_id);

CREATE INDEX IF NOT EXISTS idx_fake_holds_account ON fake_account_holds(account_id, state);

CREATE INDEX IF NOT EXISTS idx_fake_holds_state_expires ON fake_account_holds(state, expires_at);

CREATE INDEX IF NOT EXISTS idx_fake_movements_account ON fake_account_movements(account_id, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_fake_clearing_gateway ON fake_clearing_entries(gateway_code, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_fake_clearing_tx ON fake_clearing_entries(transaction_id);
