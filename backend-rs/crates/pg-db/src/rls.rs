//! Row Level Security (RLS) runtime enforcement and schema verification (E-DB-04 / E-DB-05).

#![forbid(unsafe_code)]

use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::error::DbError;

pub const MERCHANT_RUNTIME_ROLE: &str = "pgw_merchant_rt";
pub const CORE_RUNTIME_ROLE: &str = "pgw_core_rt";
pub const WORKER_RUNTIME_ROLE: &str = "pgw_worker_rt";
pub const REPORT_READONLY_ROLE: &str = "pgw_report_ro";
pub const TENANT_SETTING_KEY: &str = "app.tenant_id";
/// Alias requested by the v3.3 P2 mandate; kept in sync with [`TENANT_SETTING_KEY`].
pub const TENANT_MERCHANT_SETTING_KEY: &str = "app.current_merchant_id";
pub const TENANT_POLICY_NAME: &str = "pgw_tenant_isolation";

/// Canonical list of tenant-scoped tables protected by `pgw_tenant_isolation` RLS policies.
pub const TENANT_RLS_TABLES: &[&str] = &[
    "payment_attempts",
    "payment_links",
    "applications",
    "wallets",
    "access_tokens",
    "merchant_webhook_endpoints",
    "merchant_webhook_deliveries",
    "cashout_requests",
    "disputes",
    "adjustments",
    "notifications",
    "merchant_events",
    "merchant_report_specs",
    "merchant_report_chrome_specs",
    "rm_merchant_daily_stats",
];

/// Switch the active transaction into least-privilege merchant runtime role (`pgw_merchant_rt`)
/// and bind `app.tenant_id` locally for the duration of the transaction (`SET LOCAL`).
///
/// Any query executed afterwards inside this transaction automatically filters to `merchant_id`
/// via PostgreSQL RLS and fails closed (0 rows / policy error) if unbound.
pub async fn apply_merchant_tenant_context(
    conn: &mut PgConnection,
    merchant_id: Uuid,
) -> Result<(), DbError> {
    // One round trip: the role switch and both GUCs are transaction-local (`SET LOCAL` semantics).
    sqlx::query(
        "SELECT set_config('role', 'pgw_merchant_rt', true), \
                set_config('app.tenant_id', $1, true), \
                set_config('app.current_merchant_id', $1, true)",
    )
    .bind(merchant_id.to_string())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Inspect live PostgreSQL system catalogs (`pg_class`, `pg_policies`) and return any tenant
/// table missing RLS activation or the `pgw_tenant_isolation` policy.
pub async fn find_tables_missing_tenant_rls(pool: &PgPool) -> Result<Vec<String>, DbError> {
    let mut missing = Vec::new();
    for table in TENANT_RLS_TABLES {
        let row = sqlx::query(
            "SELECT c.relrowsecurity AS rls_enabled,
                    EXISTS (
                        SELECT 1
                          FROM pg_policies p
                         WHERE p.schemaname = 'public'
                           AND p.tablename = c.relname
                           AND p.policyname = $2
                    ) AS has_policy
               FROM pg_class c
               JOIN pg_namespace n ON n.oid = c.relnamespace
              WHERE n.nspname = 'public'
                AND c.relname = $1",
        )
        .bind(table)
        .bind(TENANT_POLICY_NAME)
        .fetch_optional(pool)
        .await?;

        let ok = row.is_some_and(|r| {
            r.try_get::<bool, _>("rls_enabled").unwrap_or(false)
                && r.try_get::<bool, _>("has_policy").unwrap_or(false)
        });
        if !ok {
            missing.push((*table).to_owned());
        }
    }
    Ok(missing)
}
