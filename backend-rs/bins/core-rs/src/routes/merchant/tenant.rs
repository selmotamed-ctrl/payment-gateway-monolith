//! GAP-092 defence-in-depth: bind the authenticated merchant to every merchant-channel
//! transaction so PostgreSQL Row Level Security is active even if a handler filter is ever
//! missed.
//!
//! The pooled core login (`pgw_app_login`) is a member of the `pgw_merchant_rt` group role. Each
//! merchant transaction switches to that role locally and binds `app.tenant_id` (the key the
//! `pgw_tenant_isolation` policies read) plus the `app.current_merchant_id` alias. `SET LOCAL`
//! scope ends with the transaction, so the pooled connection returns to the trusted cross-tenant
//! role for the next request.
//!
//! The switch is one round trip: `SET LOCAL ROLE` and both `set_config(..., true)` calls are sent
//! as a single statement. A transaction started through [`begin_merchant_tx`] therefore costs one
//! extra round trip against a merchant *write*; the checkout hot path never uses it.

use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use crate::state::AppState;

/// SQL that switches the transaction into the merchant runtime role and binds the tenant.
pub const MERCHANT_TENANT_SCOPE_SQL: &str = "SELECT set_config('role', 'pgw_merchant_rt', true), \
     set_config('app.tenant_id', $1, true), \
     set_config('app.current_merchant_id', $1, true)";

/// Begin a merchant-channel transaction with RLS scope applied.
pub async fn begin_merchant_tx(
    state: &AppState,
    merchant_id: Uuid,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut tx = state.pools.main.begin().await?;
    apply_merchant_scope(&mut tx, merchant_id).await?;
    Ok(tx)
}

/// Apply (or re-apply) the merchant scope inside an existing transaction.
pub async fn apply_merchant_scope(
    conn: &mut PgConnection,
    merchant_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(MERCHANT_TENANT_SCOPE_SQL)
        .bind(merchant_id.to_string())
        .execute(&mut *conn)
        .await
        .map(|_| ())
}
