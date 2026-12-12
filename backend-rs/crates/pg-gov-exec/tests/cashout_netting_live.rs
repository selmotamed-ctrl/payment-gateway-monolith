//! Database-gated integration test for the commission netting that runs before a cash-out payout.
//!
//! Port of the cash-out half of `engine/ledger/commissionNetting.ts` exercised through
//! [`pg_gov_exec::finance::net_commission_before_cashout`], the helper the admin
//! `POST /internal/admin/cashouts/:id/process` route calls. It runs against `PG_TEST_DATABASE_URL`
//! (default `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`, schema 46) and
//! prints a `SKIP:` line when that database is unreachable, so `cargo test -p pg-gov-exec` is green
//! on a machine without PostgreSQL.
//!
//! `journal_entries`, `journal_lines`, `audit_log` and `outbox_events` are append-only, so every
//! fixture and every write happens inside one transaction that is **rolled back**: nothing this
//! file creates survives the test.
//!
//! The merchant-direct receivable is seeded as a merchant-level `COMMISSION_NETTING` entry (the
//! third branch of the movement SQL) instead of a payment attempt: that keeps the fixture to a
//! merchant, a wallet and four GL accounts, while the amount attributed to the merchant is exactly
//! the one the netting has to collect.

use std::str::FromStr;
use std::time::Duration;

use pg_domain_ledger::{AccountType, LedgerScenario};
use pg_gov_exec::finance::{
    merchant_receivable, net_commission_before_cashout, netting_ref_id, CashoutNettingInput,
};
use pg_gov_exec::templates::{build_ledger_template, TemplateInput};
use pg_ledger::{
    post_entry, wallet_ledger_balance, AccountSelector, JournalTemplate, LedgerLineTemplate,
    PostContext, PostOptions,
};
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

const DEFAULT_TEST_DATABASE_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

/// A dedicated currency so the seeded `LYD`/`USD`/`EUR` accounts of a populated stack can never
/// satisfy a lookup. Uncommitted rows of concurrent tests are invisible, so every test still
/// resolves only the accounts it seeded itself.
const CURRENCY: &str = "XTS";

fn dec(raw: &str) -> Decimal {
    Decimal::from_str(raw).expect("test decimal")
}

async fn test_pool() -> Option<PgPool> {
    let url = std::env::var("PG_TEST_DATABASE_URL")
        .unwrap_or_else(|_| DEFAULT_TEST_DATABASE_URL.to_owned());
    let attempt = async {
        PgPool::connect(&url)
            .await
            .map_err(|error| error.to_string())
    };
    let pool = match tokio::time::timeout(Duration::from_secs(3), attempt).await {
        Ok(Ok(pool)) => pool,
        _ => {
            eprintln!("skip: PostgreSQL not reachable at {url}");
            return None;
        }
    };
    let probe: Result<String, _> = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&pool)
        .await;
    if probe.is_err() {
        eprintln!("skip: PostgreSQL session failed at {url}");
        return None;
    }
    Some(pool)
}

struct Fixture {
    merchant_id: Uuid,
    wallet_id: Uuid,
    wallet_gl_account_id: Uuid,
    treasury_account_id: Uuid,
    income_account_id: Uuid,
    receivable_account_id: Uuid,
    cashout_id: Uuid,
}

async fn insert_account(
    conn: &mut PgConnection,
    account_type: AccountType,
    owner: Option<&str>,
) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gl_accounts (id, updated_at, account_type, owner_id, currency, shard_count) \
         VALUES ($1, now(), $2::\"GlAccountType\", $3, $4, 1)",
    )
    .bind(id)
    .bind(account_type.as_str())
    .bind(owner)
    .bind(CURRENCY)
    .execute(&mut *conn)
    .await
    .expect("insert GL account");
    id
}

fn context(fixture: &Fixture) -> PostContext {
    PostContext::new()
        .with_merchant(fixture.merchant_id.to_string())
        .with_currency(CURRENCY)
        .with_account(AccountType::MerchantWallet, fixture.wallet_gl_account_id)
        .with_account(AccountType::Treasury, fixture.treasury_account_id)
        .with_account(
            AccountType::CommissionReceivable,
            fixture.receivable_account_id,
        )
        .with_account(AccountType::PlatformIncome, fixture.income_account_id)
}

/// `seed`: a merchant, its ACTIVE wallet, a treasury/income/receivable set of accounts, a funded
/// wallet (`Dr TREASURY / Cr MERCHANT_WALLET`) and a `PROCESSING` cash-out that already reserves
/// part of the balance.
async fn seed(
    conn: &mut PgConnection,
    wallet_funding: Decimal,
    cashout_amount: Decimal,
) -> Fixture {
    let merchant_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO merchants (id, updated_at, legal_name, trade_name, onboarding_channel, \
                                country) \
         VALUES ($1, now(), 'Cash-out netting test merchant', 'Netting test', 'DIRECT', 'LY')",
    )
    .bind(merchant_id)
    .execute(&mut *conn)
    .await
    .expect("insert merchant");

    let wallet_gl_account_id = insert_account(
        conn,
        AccountType::MerchantWallet,
        Some(&merchant_id.to_string()),
    )
    .await;
    let treasury_account_id = insert_account(conn, AccountType::Treasury, None).await;
    let income_account_id = insert_account(conn, AccountType::PlatformIncome, None).await;
    let receivable_account_id = insert_account(conn, AccountType::CommissionReceivable, None).await;

    let wallet_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO wallets (id, updated_at, merchant_id, gl_account_id, currency, status) \
         VALUES ($1, now(), $2, $3, $4, 'ACTIVE'::\"WalletStatus\")",
    )
    .bind(wallet_id)
    .bind(merchant_id)
    .bind(wallet_gl_account_id)
    .bind(CURRENCY)
    .execute(&mut *conn)
    .await
    .expect("insert wallet");

    let cashout_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO cashout_requests \
           (id, updated_at, merchant_id, wallet_id, amount, destination_bank_json, state) \
         VALUES ($1, now(), $2, $3, $4, '{}'::jsonb, 'PROCESSING'::\"CashoutState\")",
    )
    .bind(cashout_id)
    .bind(merchant_id)
    .bind(wallet_id)
    .bind(cashout_amount)
    .execute(&mut *conn)
    .await
    .expect("insert cash-out request");

    let fixture = Fixture {
        merchant_id,
        wallet_id,
        wallet_gl_account_id,
        treasury_account_id,
        income_account_id,
        receivable_account_id,
        cashout_id,
    };

    // Fund the wallet: Dr TREASURY / Cr MERCHANT_WALLET.
    let funding = JournalTemplate::new(
        "ADJUSTMENT",
        format!("pg-gov-exec-cashout-funding-{}", Uuid::now_v7()),
        "Cash-out netting test funding",
        CURRENCY,
    )
    .with_line(LedgerLineTemplate::debit(
        wallet_funding,
        AccountSelector::new(AccountType::Treasury),
    ))
    .with_line(LedgerLineTemplate::credit(
        wallet_funding,
        AccountSelector::new(AccountType::MerchantWallet).with_account_id(wallet_gl_account_id),
    ));
    post_entry(conn, &funding, &PostOptions::new(context(&fixture)))
        .await
        .expect("fund the wallet");

    fixture
}

/// `seed_receivable`: a merchant-level commission recognition (`Dr COMMISSION_RECEIVABLE /
/// Cr PLATFORM_INCOME`) keyed `netting:<merchant>:daily:<date>:<account>`, exactly the shape the
/// movement SQL attributes to the merchant through the ref prefix.
async fn seed_receivable(conn: &mut PgConnection, fixture: &Fixture, amount: Decimal) {
    let ref_id = netting_ref_id(
        fixture.merchant_id,
        "daily:2026-11-29",
        fixture.receivable_account_id,
    );
    let recognition = JournalTemplate::new(
        "COMMISSION_NETTING",
        ref_id,
        "Merchant-direct commission recognition (fixture)",
        CURRENCY,
    )
    .with_line(LedgerLineTemplate::debit(
        amount,
        AccountSelector::new(AccountType::CommissionReceivable)
            .with_account_id(fixture.receivable_account_id),
    ))
    .with_line(LedgerLineTemplate::credit(
        amount,
        AccountSelector::new(AccountType::PlatformIncome)
            .with_account_id(fixture.income_account_id),
    ));
    post_entry(conn, &recognition, &PostOptions::new(context(fixture)))
        .await
        .expect("seed the commission receivable");
}

fn cashout_input(fixture: &Fixture) -> CashoutNettingInput {
    CashoutNettingInput {
        merchant_id: fixture.merchant_id,
        wallet_id: fixture.wallet_id,
        wallet_gl_account_id: fixture.wallet_gl_account_id,
        currency: CURRENCY.to_owned(),
        cashout_id: fixture.cashout_id,
    }
}

fn cashout_template(fixture: &Fixture, amount: Decimal) -> JournalTemplate {
    let mut template = build_ledger_template(
        LedgerScenario::Cashout,
        &TemplateInput::amount(amount),
        CURRENCY,
    )
    .expect("cash-out template");
    template.ref_id = fixture.cashout_id.to_string();
    template
}

async fn netting_entry_id(conn: &mut PgConnection, ref_id: &str) -> Uuid {
    sqlx::query_scalar(
        "SELECT id FROM journal_entries \
          WHERE ref_type = 'COMMISSION_NETTING'::\"JournalRefType\" AND ref_id = $1",
    )
    .bind(ref_id)
    .fetch_one(&mut *conn)
    .await
    .expect("the netting entry")
}

#[tokio::test]
async fn nets_the_receivable_then_posts_the_payout_in_the_same_transaction() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = pool.begin().await.expect("transaction");
    // 100 funded, a 30 cash-out already PROCESSING (reserved), 10 of merchant-direct commission
    // owed: the netting may collect 10 and must leave the 30 untouched.
    let fixture = seed(&mut tx, dec("100"), dec("30")).await;
    seed_receivable(&mut tx, &fixture, dec("10")).await;

    let template = cashout_template(&fixture, dec("30"));
    let ctx = context(&fixture);
    let outcome = net_commission_before_cashout(
        &mut tx,
        (&template, &ctx),
        &cashout_input(&fixture),
        true,
        false,
        false,
    )
    .await
    .expect("net before the payout");

    assert_eq!(outcome.wallet_balance, dec("100"));
    assert_eq!(outcome.receivable_before, dec("10"));
    assert_eq!(outcome.netted, dec("10"));
    assert!(!outcome.dry_run);
    assert_eq!(outcome.available_after_netting(), dec("90"));

    // The netting entry is the NETTING stage of MERCHANT_DIRECT_CONFIRMATION, keyed per cash-out.
    let ref_id = netting_ref_id(
        fixture.merchant_id,
        &format!("cashout:{}", fixture.cashout_id),
        fixture.receivable_account_id,
    );
    let entry_id = netting_entry_id(&mut tx, &ref_id).await;
    let lines: Vec<(String, Decimal, Uuid)> = sqlx::query_as(
        "SELECT direction::text, amount, gl_account_id FROM journal_lines \
          WHERE entry_id = $1 ORDER BY direction::text",
    )
    .bind(entry_id)
    .fetch_all(&mut *tx)
    .await
    .expect("the netting lines");
    assert_eq!(lines.len(), 2);
    // Cr COMMISSION_RECEIVABLE 10 (direction CREDIT) / Dr MERCHANT_WALLET 10 (direction DEBIT).
    assert_eq!(lines[0].0, "CREDIT");
    assert_eq!(lines[0].1, dec("10"));
    assert_eq!(lines[0].2, fixture.receivable_account_id);
    assert_eq!(lines[1].0, "DEBIT");
    assert_eq!(lines[1].1, dec("10"));
    assert_eq!(lines[1].2, fixture.wallet_gl_account_id);

    // The receivable is collected, the wallet holds 90 and the payout still has its 30.
    let receivable = merchant_receivable(&mut tx, fixture.merchant_id, Some(CURRENCY))
        .await
        .expect("merchant receivable");
    assert_eq!(receivable, Decimal::ZERO);
    let balance = wallet_ledger_balance(&mut tx, fixture.wallet_gl_account_id)
        .await
        .expect("wallet balance");
    assert_eq!(balance, dec("90"));
    assert!(balance >= dec("30"));

    // Post the payout like the route does after the netting.
    let posted = post_entry(&mut tx, &template, &PostOptions::new(ctx.clone()))
        .await
        .expect("post the payout");
    assert!(posted.created);
    let balance = wallet_ledger_balance(&mut tx, fixture.wallet_gl_account_id)
        .await
        .expect("wallet balance after the payout");
    assert_eq!(balance, dec("60"));
    let treasury = sqlx::query_scalar::<_, Decimal>(
        "SELECT current_balance FROM gl_account_shards WHERE gl_account_id = $1",
    )
    .bind(fixture.treasury_account_id)
    .fetch_one(&mut *tx)
    .await
    .expect("treasury balance");
    // 100 funded out, 30 paid in.
    assert_eq!(treasury, dec("70"));

    // `COMMISSION_NETTED` is audited once as the system actor.
    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE action = 'COMMISSION_NETTED' AND entity_id = $1",
    )
    .bind(fixture.merchant_id.to_string())
    .fetch_one(&mut *tx)
    .await
    .expect("the COMMISSION_NETTED audit");
    assert_eq!(audits, 1);

    // A repeated approval of the same cash-out cannot net the same receivable twice: the second
    // preparation sees the netting key and the fresh receivable and does nothing.
    let again = net_commission_before_cashout(
        &mut tx,
        (&template, &ctx),
        &cashout_input(&fixture),
        true,
        false,
        false,
    )
    .await
    .expect("second netting attempt");
    assert_eq!(again.netted, Decimal::ZERO);
    assert_eq!(again.receivable_before, Decimal::ZERO);

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn netting_collects_only_what_the_open_cashouts_leave_available() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = pool.begin().await.expect("transaction");
    // 100 funded, 30 reserved by the cash-out, 500 owed: at most 70 can be collected, and the
    // payout's 30 must survive.
    let fixture = seed(&mut tx, dec("100"), dec("30")).await;
    seed_receivable(&mut tx, &fixture, dec("500")).await;

    let template = cashout_template(&fixture, dec("30"));
    let outcome = net_commission_before_cashout(
        &mut tx,
        (&template, &context(&fixture)),
        &cashout_input(&fixture),
        true,
        false,
        false,
    )
    .await
    .expect("net before the payout");

    assert_eq!(outcome.wallet_balance, dec("100"));
    assert_eq!(outcome.netted, dec("70"));
    assert_eq!(outcome.available_after_netting(), dec("30"));
    // The remainder stays receivable and is carried forward.
    let receivable = merchant_receivable(&mut tx, fixture.merchant_id, Some(CURRENCY))
        .await
        .expect("merchant receivable");
    assert_eq!(receivable, dec("430"));

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn a_dry_run_audits_the_proposal_without_moving_money() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = pool.begin().await.expect("transaction");
    let fixture = seed(&mut tx, dec("100"), dec("30")).await;
    seed_receivable(&mut tx, &fixture, dec("10")).await;

    let template = cashout_template(&fixture, dec("30"));
    let outcome = net_commission_before_cashout(
        &mut tx,
        (&template, &context(&fixture)),
        &cashout_input(&fixture),
        true,
        true,
        false,
    )
    .await
    .expect("dry-run netting");

    assert!(outcome.dry_run);
    assert_eq!(outcome.wallet_balance, dec("100"));
    assert_eq!(outcome.netted, Decimal::ZERO);
    assert_eq!(outcome.available_after_netting(), dec("100"));
    let receivable = merchant_receivable(&mut tx, fixture.merchant_id, Some(CURRENCY))
        .await
        .expect("merchant receivable");
    assert_eq!(receivable, dec("10"));
    let posted: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM journal_entries \
          WHERE ref_type = 'COMMISSION_NETTING'::\"JournalRefType\" AND ref_id LIKE $1",
    )
    .bind(format!("netting:{}:cashout:%", fixture.merchant_id))
    .fetch_one(&mut *tx)
    .await
    .expect("netting entries");
    assert_eq!(posted, 0);
    let proposed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log \
          WHERE action = 'COMMISSION_NETTING_PROPOSED' AND entity_id = $1",
    )
    .bind(fixture.merchant_id.to_string())
    .fetch_one(&mut *tx)
    .await
    .expect("the proposed audit");
    assert_eq!(proposed, 1);

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn the_switch_skips_the_netting_and_only_locks_the_wallet() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = pool.begin().await.expect("transaction");
    let fixture = seed(&mut tx, dec("100"), dec("30")).await;
    seed_receivable(&mut tx, &fixture, dec("10")).await;

    let template = cashout_template(&fixture, dec("30"));
    let outcome = net_commission_before_cashout(
        &mut tx,
        (&template, &context(&fixture)),
        &cashout_input(&fixture),
        false,
        false,
        false,
    )
    .await
    .expect("netting disabled");

    assert_eq!(outcome.wallet_balance, dec("100"));
    assert_eq!(outcome.netted, Decimal::ZERO);
    let receivable = merchant_receivable(&mut tx, fixture.merchant_id, Some(CURRENCY))
        .await
        .expect("merchant receivable");
    assert_eq!(receivable, dec("10"));

    tx.rollback().await.expect("rollback");
}

/// A sanity check on the fixture itself: the movement SQL must attribute the seeded recognition to
/// the merchant, otherwise every assertion above would be vacuous.
#[tokio::test]
async fn the_fixture_recognition_is_attributed_to_the_merchant() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = pool.begin().await.expect("transaction");
    let fixture = seed(&mut tx, dec("100"), dec("30")).await;
    seed_receivable(&mut tx, &fixture, dec("12.3456")).await;
    let receivable = merchant_receivable(&mut tx, fixture.merchant_id, Some(CURRENCY))
        .await
        .expect("merchant receivable");
    assert_eq!(receivable, dec("12.3456"));
    let other_currency = merchant_receivable(&mut tx, fixture.merchant_id, Some("LYD"))
        .await
        .expect("merchant receivable in LYD");
    assert_eq!(other_currency, Decimal::ZERO);
    tx.rollback().await.expect("rollback");
}
