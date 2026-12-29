//! Real PostgreSQL 18 proof that `PgLedgerAdapter::post_confirmation_on` pins
//! `posting.wallet_gl_account_id` directly on `MERCHANT_WALLET` lines (§21.1).
//!
//! Run with:
//! `PG_TEST_DATABASE_URL=postgresql://postgres@127.0.0.1:55442/pg_fi_test REQUIRE_DB_TESTS=1 cargo test -p pg-flow-engine --test wallet_pin_pg`

use std::str::FromStr;
use std::time::Duration;

use pg_domain_ledger::{AccountType, LedgerScenario};
use pg_flow_engine::adapters::PgLedgerAdapter;
use pg_flow_engine::ports::{ConfirmationPosting, Environment, FeeBearer, OwnershipMode};
use pg_ledger::wallet_ledger_balance;
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

fn dec(raw: &str) -> Decimal {
    Decimal::from_str(raw).expect("decimal")
}

async fn insert_gl(
    conn: &mut PgConnection,
    account_type: AccountType,
    owner_id: Option<&str>,
    currency: &str,
    lifecycle_status: Option<&str>,
    shard_count: i16,
) -> Uuid {
    let id = Uuid::now_v7();
    if let Some(status) = lifecycle_status {
        sqlx::query(
            "INSERT INTO gl_accounts (id, updated_at, account_type, owner_id, currency, shard_count, lifecycle_status)
             VALUES ($1, now(), $2::\"GlAccountType\", $3, $4, $5, $6)",
        )
        .bind(id)
        .bind(account_type.as_str())
        .bind(owner_id)
        .bind(currency)
        .bind(shard_count)
        .bind(status)
        .execute(&mut *conn)
        .await
        .expect("insert gl_account");
    } else {
        sqlx::query(
            "INSERT INTO gl_accounts (id, updated_at, account_type, owner_id, currency, shard_count)
             VALUES ($1, now(), $2::\"GlAccountType\", $3, $4, $5)",
        )
        .bind(id)
        .bind(account_type.as_str())
        .bind(owner_id)
        .bind(currency)
        .bind(shard_count)
        .execute(&mut *conn)
        .await
        .expect("insert gl_account");
    }
    id
}

#[tokio::test]
async fn confirmation_adapter_credits_only_pinned_wallet_not_oldest_orphan() {
    let url = std::env::var("PG_TEST_DATABASE_URL").unwrap_or_else(|_| {
        "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
    });
    let require = std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1");
    let pool = match tokio::time::timeout(Duration::from_secs(3), PgPool::connect(&url)).await {
        Ok(Ok(p)) => p,
        _ if !require => {
            eprintln!("skip: PostgreSQL unreachable at {url}");
            return;
        }
        other => panic!("REQUIRE_DB_TESTS=1 connect failed at {url}: {other:?}"),
    };

    let ccy = "XFP";
    let mut tx = pool.begin().await.expect("begin");
    let merchant_id = Uuid::now_v7();
    let owner = merchant_id.to_string();
    sqlx::query(
        "INSERT INTO merchants (id, updated_at, legal_name, trade_name, onboarding_channel, status, kyb_status, risk_tier, country)
         VALUES ($1, now(), 'Pin Merchant', 'Pin Merchant', 'BACKOFFICE', 'ACTIVE', 'VERIFIED', 'LOW', 'LY')",
    )
    .bind(merchant_id)
    .execute(&mut *tx)
    .await
    .expect("insert merchant");

    let has_lifecycle: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_name='gl_accounts' AND column_name='lifecycle_status')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let lc = has_lifecycle.then_some("ACTIVE");

    let _treasury = insert_gl(&mut tx, AccountType::Treasury, None, ccy, lc, 4).await;
    let _clearing = insert_gl(&mut tx, AccountType::GatewayClearing, None, ccy, lc, 4).await;
    let _income = insert_gl(&mut tx, AccountType::PlatformIncome, None, ccy, lc, 4).await;
    let _gw_exp = insert_gl(&mut tx, AccountType::GatewayFeeExpense, None, ccy, lc, 4).await;
    let _gw_acc = insert_gl(&mut tx, AccountType::GatewayFeeAccrual, None, ccy, lc, 4).await;

    // Orphan GL A ordered strictly before active wallets B and C.
    let gl_a_orphan = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        ccy,
        lc,
        1,
    )
    .await;
    let gl_b = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        ccy,
        lc,
        4,
    )
    .await;
    let gl_c = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        ccy,
        lc,
        4,
    )
    .await;

    for (gl, name) in [(gl_b, "Wallet B"), (gl_c, "Wallet C")] {
        sqlx::query(
            "INSERT INTO wallets (id, updated_at, merchant_id, gl_account_id, currency, name, status)
             VALUES ($1, now(), $2, $3, $4, $5, 'ACTIVE')",
        )
        .bind(Uuid::now_v7())
        .bind(merchant_id)
        .bind(gl)
        .bind(ccy)
        .bind(name)
        .execute(&mut *tx)
        .await
        .expect("insert wallet");
    }

    let adapter = PgLedgerAdapter::new(pool.clone());
    let posting = ConfirmationPosting {
        attempt_id: Uuid::now_v7().to_string(),
        ownership_mode: OwnershipMode::PlatformClearing,
        fee_bearer: FeeBearer::MerchantAbsorbs,
        fee_accrual: true,
        amount: dec("25.0000"),
        surcharge_amount: dec("0.0000"),
        commission_amount: dec("0.7500"),
        merchant_amount: dec("24.2500"),
        gateway_fee_amount: Some(dec("0.3000")),
        provider_fee_amount: None,
        scenario: LedgerScenario::PlatformHeldFeeAccrual,
        merchant_id: Some(owner),
        gateway_id: None,
        credential_set_id: None,
        wallet_gl_account_id: Some(gl_c.to_string()),
        currency: ccy.to_owned(),
        env: Environment::Sandbox,
    };
    adapter
        .post_confirmation_on(&mut tx, &posting)
        .await
        .expect("post confirmation");

    let bal_a = wallet_ledger_balance(&mut tx, gl_a_orphan).await.unwrap();
    let bal_b = wallet_ledger_balance(&mut tx, gl_b).await.unwrap();
    let bal_c = wallet_ledger_balance(&mut tx, gl_c).await.unwrap();

    assert_eq!(
        bal_a,
        dec("0.0000"),
        "orphan GL A must NOT be credited (got {bal_a})"
    );
    assert_eq!(
        bal_b,
        dec("0.0000"),
        "wallet B must NOT be credited (got {bal_b})"
    );
    assert_eq!(
        bal_c,
        dec("24.2500"),
        "intended wallet C MUST receive 24.2500 (got {bal_c})"
    );

    tx.rollback().await.expect("rollback");
}
