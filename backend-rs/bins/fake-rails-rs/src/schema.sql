PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS fake_schema_version (
  version INTEGER PRIMARY KEY
);


CREATE TABLE fake_account_holds (
  id TEXT PRIMARY KEY,
  account_id TEXT NOT NULL REFERENCES fake_accounts(id) ON DELETE CASCADE,
  transaction_id TEXT NOT NULL,
  amount_lyd TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'HELD',
  expires_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX', currency TEXT NOT NULL DEFAULT 'LYD',
  UNIQUE(transaction_id)
);

CREATE TABLE fake_account_movements (
  id TEXT PRIMARY KEY,
  account_id TEXT NOT NULL REFERENCES fake_accounts(id) ON DELETE CASCADE,
  transaction_id TEXT,
  direction TEXT NOT NULL,
  amount_lyd TEXT NOT NULL,
  available_before_lyd TEXT NOT NULL,
  available_after_lyd TEXT NOT NULL,
  reason TEXT NOT NULL,
  actor TEXT NOT NULL DEFAULT 'system',
  created_at TEXT NOT NULL
, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX', currency TEXT NOT NULL DEFAULT 'LYD');

CREATE TABLE fake_account_resets (
  id TEXT PRIMARY KEY,
  merchant_id TEXT,
  actor TEXT NOT NULL,
  summary_json TEXT NOT NULL,
  created_at TEXT NOT NULL
, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX');

CREATE TABLE fake_accounts (
  id TEXT PRIMARY KEY,
  rail_code TEXT NOT NULL,
  gateway_code TEXT NOT NULL,
  merchant_id TEXT,
  instrument_type TEXT NOT NULL DEFAULT 'MOBILE_WALLET',
  identifier TEXT NOT NULL,
  holder_name TEXT NOT NULL,
  secret_pin TEXT NOT NULL DEFAULT '1234',
  expiry TEXT DEFAULT '12/28',
  currency TEXT NOT NULL DEFAULT 'LYD',
  available_balance_lyd TEXT NOT NULL DEFAULT '5000.0000',
  reserved_balance_lyd TEXT NOT NULL DEFAULT '0.0000',
  daily_limit_lyd TEXT NOT NULL DEFAULT '10000.0000',
  daily_spent_lyd TEXT NOT NULL DEFAULT '0.0000',
  daily_spent_date TEXT,
  status TEXT NOT NULL DEFAULT 'ACTIVE',
  static_otp TEXT,
  preset_fault TEXT,
  notes TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX');

CREATE TABLE fake_clearing_entries (
  id TEXT PRIMARY KEY,
  transaction_id TEXT NOT NULL,
  gateway_code TEXT NOT NULL,
  rail_code TEXT NOT NULL,
  account_id TEXT,
  our_reference TEXT,
  provider_reference TEXT,
  currency TEXT NOT NULL DEFAULT 'LYD',
  status TEXT NOT NULL DEFAULT 'PAID',
  entry_type TEXT NOT NULL,
  amount_lyd TEXT NOT NULL,
  gateway_fee_lyd TEXT NOT NULL DEFAULT '0.0000',
  settled_at TEXT,
  statement_included_at TEXT,
  statement_run_id TEXT,
  created_at TEXT NOT NULL
, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX');

CREATE TABLE fake_idempotency_keys (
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

CREATE TABLE "fake_merchant_clearing_pools" (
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

CREATE TABLE fake_portal_audit (
  id TEXT PRIMARY KEY,
  actor TEXT NOT NULL,
  action TEXT NOT NULL,
  target TEXT,
  payload_json TEXT NOT NULL,
  created_at TEXT NOT NULL
, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX');

CREATE TABLE fake_provider_credentials (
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

CREATE TABLE "fake_rail_scenarios" (
  rail_code TEXT NOT NULL,
  gateway_code TEXT NOT NULL,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX',
  config_json TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  PRIMARY KEY (rail_code, execution_plane)
);

CREATE TABLE fake_statements (
  id TEXT PRIMARY KEY,
  gateway_code TEXT NOT NULL,
  format TEXT NOT NULL,
  window_start TEXT NOT NULL,
  window_end TEXT NOT NULL,
  anomaly_json TEXT NOT NULL,
  row_count INTEGER NOT NULL,
  created_at TEXT NOT NULL
, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX', currency TEXT NOT NULL DEFAULT 'LYD');

CREATE TABLE fake_portal_sessions (
  jti TEXT PRIMARY KEY,
  username TEXT NOT NULL,
  role TEXT NOT NULL,
  execution_plane_scope TEXT,
  merchant_scope TEXT,
  csrf_token TEXT NOT NULL,
  legacy_admin INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  revoked_at INTEGER
);

CREATE TABLE fake_portal_login_attempts (
  id TEXT PRIMARY KEY,
  bucket TEXT NOT NULL,
  attempted_at INTEGER NOT NULL
);

CREATE TABLE fake_step_events (
  id TEXT PRIMARY KEY,
  transaction_id TEXT,
  gateway_code TEXT NOT NULL,
  phase TEXT NOT NULL,
  method TEXT NOT NULL,
  path TEXT NOT NULL,
  request_headers_json TEXT NOT NULL,
  request_body_raw TEXT NOT NULL,
  response_status INTEGER,
  response_body_raw TEXT,
  injected_fault TEXT,
  duration_ms INTEGER NOT NULL,
  created_at TEXT NOT NULL
, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX');

CREATE TABLE fake_transactions (
  id TEXT PRIMARY KEY,
  gateway_code TEXT NOT NULL,
  rail_code TEXT NOT NULL,
  env TEXT NOT NULL DEFAULT 'SANDBOX',
  our_reference TEXT NOT NULL,
  provider_reference TEXT NOT NULL UNIQUE,
  network_reference TEXT,
  idempotency_key TEXT,
  requested_amount_wire TEXT NOT NULL,
  normalized_amount_lyd TEXT NOT NULL,
  settled_amount_lyd TEXT,
  gateway_fee_lyd TEXT NOT NULL DEFAULT '0.0000',
  currency TEXT NOT NULL DEFAULT 'LYD',
  collection_mode TEXT NOT NULL,
  customer_identifier_masked TEXT,
  expected_otp TEXT,
  merchant_id TEXT,
  qr_payload TEXT,
  deep_link_url TEXT,
  redirect_url TEXT,
  account_id TEXT,
  held_amount_lyd TEXT,
  status TEXT NOT NULL,
  assigned_fail_phase TEXT,
  assigned_failure_mode TEXT,
  inquiry_override_status TEXT,
  return_url TEXT,
  cancel_url TEXT,
  webhook_url TEXT,
  is_seeded_historical INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX');

CREATE TABLE fake_webhook_deliveries (
  id TEXT PRIMARY KEY,
  transaction_id TEXT,
  gateway_code TEXT NOT NULL,
  url TEXT NOT NULL,
  request_headers_json TEXT NOT NULL,
  request_body_raw TEXT NOT NULL,
  signature_valid INTEGER NOT NULL DEFAULT 1,
  attempt INTEGER NOT NULL DEFAULT 1,
  max_attempts INTEGER NOT NULL DEFAULT 1,
  state TEXT NOT NULL DEFAULT 'QUEUED',
  response_status INTEGER,
  response_body_raw TEXT,
  scheduled_for TEXT NOT NULL,
  sent_at TEXT,
  error TEXT,
  created_at TEXT NOT NULL
, execution_plane TEXT NOT NULL DEFAULT 'SANDBOX');

CREATE INDEX idx_clearing_pools_plane ON fake_merchant_clearing_pools(execution_plane, gateway_code, rail_code);

CREATE INDEX idx_fake_account_resets_plane ON fake_account_resets(execution_plane, created_at DESC);

CREATE INDEX idx_fake_accounts_gateway ON fake_accounts(gateway_code);

CREATE UNIQUE INDEX idx_fake_accounts_global_identifier
  ON fake_accounts(rail_code, identifier, execution_plane) WHERE merchant_id IS NULL;

CREATE INDEX idx_fake_accounts_merchant ON fake_accounts(merchant_id);

CREATE UNIQUE INDEX idx_fake_accounts_merchant_identifier
  ON fake_accounts(rail_code, identifier, merchant_id, execution_plane) WHERE merchant_id IS NOT NULL;

CREATE INDEX idx_fake_accounts_plane ON fake_accounts(execution_plane, rail_code, status);

CREATE INDEX idx_fake_accounts_rail ON fake_accounts(rail_code, status);

CREATE INDEX idx_fake_clearing_gateway ON fake_clearing_entries(gateway_code, created_at DESC);

CREATE INDEX idx_fake_clearing_tx ON fake_clearing_entries(transaction_id);

CREATE INDEX idx_fake_events_created ON fake_step_events(created_at DESC);

CREATE INDEX idx_fake_portal_sessions_username ON fake_portal_sessions(username);

CREATE INDEX idx_fake_portal_sessions_expires ON fake_portal_sessions(expires_at);

CREATE INDEX idx_fake_portal_login_attempts_bucket ON fake_portal_login_attempts(bucket, attempted_at);

CREATE INDEX idx_fake_events_tx ON fake_step_events(transaction_id, created_at ASC);

CREATE INDEX idx_fake_holds_account ON fake_account_holds(account_id, state);

CREATE INDEX idx_fake_holds_state_expires ON fake_account_holds(state, expires_at);

CREATE INDEX idx_fake_movements_account ON fake_account_movements(account_id, created_at DESC);

CREATE INDEX idx_fake_statements_plane ON fake_statements(execution_plane, created_at DESC);

CREATE INDEX idx_fake_tx_created ON fake_transactions(created_at DESC);

CREATE INDEX idx_fake_tx_network ON fake_transactions(gateway_code, network_reference);

CREATE INDEX idx_fake_tx_our_ref ON fake_transactions(gateway_code, our_reference);

CREATE INDEX idx_fake_tx_pending_created
  ON fake_transactions(created_at)
  WHERE status IN ('AWAITING_ACTION','INITIATED') AND is_seeded_historical = 0;

CREATE INDEX idx_fake_tx_plane ON fake_transactions(execution_plane, gateway_code, our_reference);

CREATE INDEX idx_fake_tx_provider ON fake_transactions(provider_reference);

CREATE INDEX idx_fake_tx_status ON fake_transactions(rail_code, status);

CREATE INDEX idx_fake_webhooks_plane ON fake_webhook_deliveries(execution_plane, state, scheduled_for);

CREATE INDEX idx_fake_webhooks_state ON fake_webhook_deliveries(state, scheduled_for);

CREATE INDEX idx_fake_webhooks_tx ON fake_webhook_deliveries(transaction_id, created_at DESC);

CREATE INDEX idx_idempotency_expires ON fake_idempotency_keys(expires_at);

CREATE INDEX idx_provider_credentials_merchant
  ON fake_provider_credentials(merchant_id, execution_plane);

CREATE INDEX idx_provider_credentials_scope
  ON fake_provider_credentials(provider, execution_plane, status);

CREATE INDEX idx_rail_scenarios_plane ON fake_rail_scenarios(execution_plane, rail_code);

INSERT OR IGNORE INTO fake_schema_version (version) VALUES (7);
