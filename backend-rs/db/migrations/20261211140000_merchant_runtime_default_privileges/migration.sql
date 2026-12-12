-- GAP-092: `pgw_merchant_rt` received SELECT/INSERT/UPDATE on the tables that existed at schema 48
-- (migration 20261201090000). Tables created afterwards would be unprivileged for the
-- merchant-channel role and fail closed, so future tables inherit the same grants automatically.
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE ON TABLES TO pgw_merchant_rt;
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO pgw_merchant_rt;
