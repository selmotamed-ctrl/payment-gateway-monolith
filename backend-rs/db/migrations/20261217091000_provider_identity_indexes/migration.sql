-- pgw:no-transaction
-- Concurrent provider identity indexes (schema stays 51; follow-up to 20261217090000).
SET lock_timeout = '5s';

CREATE INDEX CONCURRENTLY IF NOT EXISTS "idx_gateways_provider_classification"
  ON "gateways" ("provider_source", "provider_environment", "status");
CREATE INDEX CONCURRENTLY IF NOT EXISTS "idx_payment_attempts_provider_created"
  ON "payment_attempts" ("provider_source", "provider_environment", "created_at" DESC);
CREATE INDEX CONCURRENTLY IF NOT EXISTS "idx_gateway_wire_logs_provider_created"
  ON "gateway_wire_logs" ("provider_source", "provider_environment", "created_at" DESC);
CREATE INDEX CONCURRENTLY IF NOT EXISTS "idx_rail_routes_provider_classification"
  ON "rail_routes" ("provider_source", "provider_environment", "status");
