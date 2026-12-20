-- Provider credential schemes aligned with the runtime contract (schema v5).
--
-- The v1 CHECK constraint only accepted the legacy API_KEY/BEARER/HMAC values, while credential
-- issuance normalizes every provider profile to API_KEY, PERMANENT_TOKEN, BASIC, TOKEN_ENDPOINT,
-- REQUEST_SIGNATURE or MUTUAL_TLS (legacy BEARER/HMAC rows remain valid). Replace the constraint
-- so every supported provider family, including token-endpoint, signed-request and mTLS
-- providers, can be provisioned in the PostgreSQL runtime store.

ALTER TABLE fake_provider_credentials
  DROP CONSTRAINT IF EXISTS fake_provider_credentials_scheme_check;
ALTER TABLE fake_provider_credentials
  ADD CONSTRAINT fake_provider_credentials_scheme_check
  CHECK (scheme IN (
    'API_KEY',
    'BEARER',
    'HMAC',
    'PERMANENT_TOKEN',
    'BASIC',
    'TOKEN_ENDPOINT',
    'REQUEST_SIGNATURE',
    'MUTUAL_TLS'
  ));
