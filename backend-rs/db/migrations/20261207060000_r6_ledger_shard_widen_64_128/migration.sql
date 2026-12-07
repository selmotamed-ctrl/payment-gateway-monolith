-- Round 6: Widen GATEWAY_FEE_EXPENSE, GATEWAY_FEE_ACCRUAL, PROVIDER_FEE_EXPENSE,
-- TREASURY, GATEWAY_CLEARING, PLATFORM_INCOME to 128 shards and MERCHANT_WALLET to 64 shards
-- to reduce gl_account_shards row-lock contention under high concurrency.
UPDATE public."gl_accounts"
SET "shard_count" = 128, "updated_at" = now()
WHERE "account_type"::text IN (
  'TREASURY',
  'GATEWAY_CLEARING',
  'PLATFORM_INCOME',
  'GATEWAY_FEE_EXPENSE',
  'GATEWAY_FEE_ACCRUAL',
  'PROVIDER_FEE_EXPENSE'
)
  AND "shard_count" < 128;

UPDATE public."gl_accounts"
SET "shard_count" = 64, "updated_at" = now()
WHERE "account_type"::text = 'MERCHANT_WALLET'
  AND "shard_count" < 64;

INSERT INTO public."gl_account_shards" (
  "gl_account_id",
  "shard_id",
  "current_balance",
  "line_seq",
  "updated_at"
)
SELECT ga."id", gs."shard_id", 0, 0, now()
FROM public."gl_accounts" ga
CROSS JOIN LATERAL generate_series(0, ga."shard_count" - 1) AS gs("shard_id")
ON CONFLICT ("gl_account_id", "shard_id") DO NOTHING;
