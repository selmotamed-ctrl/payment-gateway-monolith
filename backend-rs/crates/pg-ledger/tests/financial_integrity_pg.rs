//! Real PostgreSQL 18 financial-integrity integration tests (§21.1–§21.8).
//!
//! Run against an isolated schema-55 PostgreSQL 18 database:
//! `PG_TEST_DATABASE_URL=postgresql://postgres@127.0.0.1:55442/pg_fi_test REQUIRE_DB_TESTS=1 cargo test -p pg-ledger --test financial_integrity_pg`
//!
//! Note: journal_entries / journal_lines are append-only, so most tests run inside a transaction
//! that rolls back. Concurrency and `REPEATABLE READ READ ONLY` audit tests commit using a fresh
//! unique ISO-4217-shaped test currency or scoped merchant IDs so they stay isolated.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use pg_domain_ledger::AccountType;
use pg_ledger::integrity::{
    codes, persist_audit_run, run_read_only_audit, verify_attempt_wallet_posting, AuditFilter,
    AuditMode,
};
use pg_ledger::{
    post_entry, wallet_ledger_balance, AccountCache, AccountSelector, JournalTemplate, LedgerError,
    LedgerLineTemplate, PostContext, PostOptions, PostingPurpose,
};
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

const DEFAULT_TEST_DATABASE_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";
const CURRENCY: &str = "XFI";

fn dec(raw: &str) -> Decimal {
    Decimal::from_str(raw).expect("decimal")
}

async fn test_pool() -> Option<PgPool> {
    let url = std::env::var("PG_TEST_DATABASE_URL")
        .unwrap_or_else(|_| DEFAULT_TEST_DATABASE_URL.to_owned());
    let require = std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1");
    let pool = match tokio::time::timeout(Duration::from_secs(3), PgPool::connect(&url)).await {
        Ok(Ok(pool)) => pool,
        Ok(Err(e)) => {
            if require {
                panic!("REQUIRE_DB_TESTS=1 but PostgreSQL connect failed at {url}: {e}");
            }
            eprintln!("skip: PostgreSQL unreachable at {url}: {e}");
            return None;
        }
        Err(_) => {
            if require {
                panic!("REQUIRE_DB_TESTS=1 but PostgreSQL connect timed out at {url}");
            }
            eprintln!("skip: PostgreSQL timed out at {url}");
            return None;
        }
    };
    Some(pool)
}

async fn insert_gl(
    conn: &mut PgConnection,
    account_type: AccountType,
    owner_id: Option<&str>,
    currency: &str,
    lifecycle_status: &str,
    shard_count: i16,
) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gl_accounts (id, updated_at, account_type, owner_id, currency, shard_count, lifecycle_status)
         VALUES ($1, now(), $2::\"GlAccountType\", $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(account_type.as_str())
    .bind(owner_id)
    .bind(currency)
    .bind(shard_count)
    .bind(lifecycle_status)
    .execute(&mut *conn)
    .await
    .expect("insert gl_account");
    id
}

async fn insert_merchant(conn: &mut PgConnection, suffix: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO merchants (id, updated_at, legal_name, trade_name, onboarding_channel, status, kyb_status, risk_tier, country)
         VALUES ($1, now(), $2, $2, 'BACKOFFICE', 'ACTIVE', 'VERIFIED', 'LOW', 'LY')",
    )
    .bind(id)
    .bind(format!("FI Merchant {suffix}"))
    .execute(&mut *conn)
    .await
    .expect("insert merchant");
    id
}

async fn insert_wallet(
    conn: &mut PgConnection,
    merchant_id: Uuid,
    gl_account_id: Uuid,
    currency: &str,
    name: &str,
    status: &str,
) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO wallets (id, updated_at, merchant_id, gl_account_id, currency, name, status)
         VALUES ($1, now(), $2, $3, $4, $5, $6::\"WalletStatus\")",
    )
    .bind(id)
    .bind(merchant_id)
    .bind(gl_account_id)
    .bind(currency)
    .bind(name)
    .bind(status)
    .execute(&mut *conn)
    .await
    .expect("insert wallet");
    id
}

async fn ensure_base_accounts(conn: &mut PgConnection, currency: &str) -> (Uuid, Uuid, Uuid, Uuid) {
    let treasury = insert_gl(conn, AccountType::Treasury, None, currency, "ACTIVE", 4).await;
    let income = insert_gl(
        conn,
        AccountType::PlatformIncome,
        None,
        currency,
        "ACTIVE",
        4,
    )
    .await;
    let gw_exp = insert_gl(
        conn,
        AccountType::GatewayFeeExpense,
        None,
        currency,
        "ACTIVE",
        4,
    )
    .await;
    let gw_acc = insert_gl(
        conn,
        AccountType::GatewayFeeAccrual,
        None,
        currency,
        "ACTIVE",
        4,
    )
    .await;
    (treasury, income, gw_exp, gw_acc)
}

#[tokio::test]
async fn reported_incident_multi_wallet_credits_only_intended_wallet() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = pool.begin().await.expect("begin");
    let merchant_id = insert_merchant(&mut tx, "incident").await;
    let owner = merchant_id.to_string();
    let (treasury, income, gw_exp, gw_acc) = ensure_base_accounts(&mut tx, CURRENCY).await;

    // Orphan GL account A ordered strictly earlier than active wallets B and C.
    let gl_a_orphan = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        CURRENCY,
        "ARCHIVED",
        1,
    )
    .await;
    let gl_b = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        CURRENCY,
        "ACTIVE",
        16,
    )
    .await;
    let _wallet_b = insert_wallet(
        &mut tx,
        merchant_id,
        gl_b,
        CURRENCY,
        "Main Wallet",
        "ACTIVE",
    )
    .await;
    let gl_c = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        CURRENCY,
        "ACTIVE",
        16,
    )
    .await;
    let _wallet_c = insert_wallet(
        &mut tx,
        merchant_id,
        gl_c,
        CURRENCY,
        "Main Wallet",
        "ACTIVE",
    )
    .await;

    let cache = AccountCache::new();

    // Seed C with 500.0000 opening balance.
    let opening = JournalTemplate::new(
        "ADJUSTMENT",
        format!("fi-open-{}", Uuid::now_v7()),
        "Opening balance C",
        CURRENCY,
    )
    .with_line(LedgerLineTemplate::debit(
        dec("500.0000"),
        AccountSelector::new(AccountType::Treasury).with_account_id(treasury),
    ))
    .with_line(LedgerLineTemplate::credit(
        dec("500.0000"),
        AccountSelector::new(AccountType::MerchantWallet).with_account_id(gl_c),
    ));
    let ctx = PostContext::new()
        .with_merchant(merchant_id)
        .with_currency(CURRENCY);
    post_entry(
        &mut tx,
        &opening,
        &PostOptions::new(ctx.clone())
            .with_cache(&cache)
            .with_required_currency()
            .with_required_wallet_binding()
            .with_purpose(PostingPurpose::OpeningBalance),
    )
    .await
    .expect("opening balance");

    // Confirm 25.0000 with 0.7500 commission and 0.3000 gateway fee pinned to C.
    let confirm = JournalTemplate::new(
        "PAYMENT_ATTEMPT",
        format!("fi-confirm-{}", Uuid::now_v7()),
        "Confirm 25.0000 to wallet C",
        CURRENCY,
    )
    .with_line(LedgerLineTemplate::debit(
        dec("25.0000"),
        AccountSelector::new(AccountType::Treasury).with_account_id(treasury),
    ))
    .with_line(LedgerLineTemplate::debit(
        dec("0.3000"),
        AccountSelector::new(AccountType::GatewayFeeExpense).with_account_id(gw_exp),
    ))
    .with_line(LedgerLineTemplate::credit(
        dec("24.2500"),
        AccountSelector::new(AccountType::MerchantWallet).with_account_id(gl_c),
    ))
    .with_line(LedgerLineTemplate::credit(
        dec("0.7500"),
        AccountSelector::new(AccountType::PlatformIncome).with_account_id(income),
    ))
    .with_line(LedgerLineTemplate::credit(
        dec("0.3000"),
        AccountSelector::new(AccountType::GatewayFeeAccrual).with_account_id(gw_acc),
    ));
    post_entry(
        &mut tx,
        &confirm,
        &PostOptions::new(ctx)
            .with_cache(&cache)
            .with_required_currency()
            .with_required_wallet_binding(),
    )
    .await
    .expect("confirm pinned to C");

    assert_eq!(
        wallet_ledger_balance(&mut tx, gl_a_orphan).await.unwrap(),
        dec("0.0000")
    );
    assert_eq!(
        wallet_ledger_balance(&mut tx, gl_b).await.unwrap(),
        dec("0.0000")
    );
    assert_eq!(
        wallet_ledger_balance(&mut tx, gl_c).await.unwrap(),
        dec("524.2500")
    );

    // Unpinned lookup with 2 active wallets MUST fail closed with AmbiguousAccount.
    let unpinned = JournalTemplate::new(
        "PAYMENT_ATTEMPT",
        format!("fi-ambig-{}", Uuid::now_v7()),
        "Unpinned ambiguous wallet",
        CURRENCY,
    )
    .with_line(LedgerLineTemplate::debit(
        dec("10.0000"),
        AccountSelector::new(AccountType::Treasury).with_account_id(treasury),
    ))
    .with_line(LedgerLineTemplate::credit(
        dec("10.0000"),
        AccountSelector::new(AccountType::MerchantWallet),
    ));
    let err = post_entry(
        &mut tx,
        &unpinned,
        &PostOptions::new(
            PostContext::new()
                .with_merchant(merchant_id)
                .with_currency(CURRENCY),
        )
        .with_required_currency()
        .with_required_wallet_binding(),
    )
    .await
    .expect_err("ambiguous unpinned lookup must fail");
    assert_eq!(err.code(), "GL_ACCOUNT_AMBIGUOUS");

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn invalid_account_pins_and_lifecycle_rules_fail_closed() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = pool.begin().await.expect("begin");
    let m1 = insert_merchant(&mut tx, "m1").await;
    let m2 = insert_merchant(&mut tx, "m2").await;
    let o1 = m1.to_string();
    let o2 = m2.to_string();
    let (treasury, _, _, _) = ensure_base_accounts(&mut tx, CURRENCY).await;
    let _suspense_other =
        insert_gl(&mut tx, AccountType::Suspense, None, CURRENCY, "ACTIVE", 1).await;
    let gl_m1 = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&o1),
        CURRENCY,
        "ACTIVE",
        4,
    )
    .await;
    let _w1 = insert_wallet(&mut tx, m1, gl_m1, CURRENCY, "W1", "ACTIVE").await;
    let gl_m2 = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&o2),
        CURRENCY,
        "ACTIVE",
        4,
    )
    .await;
    let _w2 = insert_wallet(&mut tx, m2, gl_m2, CURRENCY, "W2", "ACTIVE").await;
    let gl_m1_usd = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&o1),
        "XFU",
        "ACTIVE",
        4,
    )
    .await;
    let _w1_usd = insert_wallet(&mut tx, m1, gl_m1_usd, "XFU", "W1-USD", "ACTIVE").await;
    let gl_m1_archived = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&o1),
        CURRENCY,
        "ARCHIVED",
        4,
    )
    .await;
    let gl_m1_unbound = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&o1),
        CURRENCY,
        "ACTIVE",
        4,
    )
    .await;

    let base_ctx = PostContext::new().with_merchant(m1).with_currency(CURRENCY);
    let make = |label: &str, sel_type: AccountType, pin: Option<Uuid>| {
        let sel = match pin {
            Some(id) => AccountSelector::new(sel_type).with_account_id(id),
            None => AccountSelector::new(sel_type),
        };
        JournalTemplate::new(
            "ADJUSTMENT",
            format!("fi-inv-{label}-{}", Uuid::now_v7()),
            label,
            CURRENCY,
        )
        .with_line(LedgerLineTemplate::debit(
            dec("5.0000"),
            AccountSelector::new(AccountType::Treasury).with_account_id(treasury),
        ))
        .with_line(LedgerLineTemplate::credit(dec("5.0000"), sel))
    };

    // 1. Wallet GL used as SUSPENSE -> ACCOUNT_TYPE_MISMATCH
    let err = post_entry(
        &mut tx,
        &make("wrong-type", AccountType::Suspense, Some(gl_m1)),
        &PostOptions::new(base_ctx.clone()).with_required_currency(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "GL_ACCOUNT_TYPE_MISMATCH");

    // 2. Another merchant's wallet -> ACCOUNT_OWNER_MISMATCH
    let err = post_entry(
        &mut tx,
        &make("wrong-owner", AccountType::MerchantWallet, Some(gl_m2)),
        &PostOptions::new(base_ctx.clone())
            .with_required_currency()
            .with_required_wallet_binding(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "GL_ACCOUNT_OWNER_MISMATCH");

    // 3. Wrong currency -> CURRENCY_MISMATCH
    let err = post_entry(
        &mut tx,
        &make("wrong-ccy", AccountType::MerchantWallet, Some(gl_m1_usd)),
        &PostOptions::new(base_ctx.clone())
            .with_required_currency()
            .with_required_wallet_binding(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "LEDGER_CURRENCY_MISMATCH");

    // 4. Archived GL on Normal forward posting -> ACCOUNT_INACTIVE
    let err = post_entry(
        &mut tx,
        &make(
            "archived-normal",
            AccountType::MerchantWallet,
            Some(gl_m1_archived),
        ),
        &PostOptions::new(base_ctx.clone())
            .with_required_currency()
            .with_required_wallet_binding(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "GL_ACCOUNT_INACTIVE");

    // 5. Unbound GL account with require_wallet_binding -> WALLET_BINDING_INVALID
    let err = post_entry(
        &mut tx,
        &make("unbound", AccountType::MerchantWallet, Some(gl_m1_unbound)),
        &PostOptions::new(base_ctx.clone())
            .with_required_currency()
            .with_required_wallet_binding(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "WALLET_GL_MAPPING_MISMATCH");

    // 6. Missing owner_id on MerchantWallet -> MISSING_SCOPE_DIMENSION (never falls back global!)
    let err = post_entry(
        &mut tx,
        &make("no-owner", AccountType::MerchantWallet, None),
        &PostOptions::new(PostContext::new().with_currency(CURRENCY)).with_required_currency(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "GL_ACCOUNT_SCOPE_REQUIRED");

    // 7. DuplicateContextOverride when TWO bare MerchantWallet lines share a single context override
    let dup_tpl = JournalTemplate::new(
        "ADJUSTMENT",
        format!("fi-inv-dup-override-{}", Uuid::now_v7()),
        "dup-override",
        CURRENCY,
    )
    .with_line(LedgerLineTemplate::debit(
        dec("5.0000"),
        AccountSelector::new(AccountType::MerchantWallet),
    ))
    .with_line(LedgerLineTemplate::credit(
        dec("5.0000"),
        AccountSelector::new(AccountType::MerchantWallet),
    ));
    let dup_ctx = base_ctx
        .clone()
        .with_account(AccountType::MerchantWallet, gl_m1);
    let err = post_entry(
        &mut tx,
        &dup_tpl,
        &PostOptions::new(dup_ctx).with_required_currency(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, LedgerError::DuplicateContextOverride { .. }));

    // 8. Archived historical account IS allowed for HistoricalCorrection with same owner/currency
    let reclass = JournalTemplate::new(
        "ADJUSTMENT",
        format!("fi-hist-{}", Uuid::now_v7()),
        "Historical reclass",
        CURRENCY,
    )
    .with_line(LedgerLineTemplate::debit(
        dec("5.0000"),
        AccountSelector::new(AccountType::MerchantWallet).with_account_id(gl_m1_archived),
    ))
    .with_line(LedgerLineTemplate::credit(
        dec("5.0000"),
        AccountSelector::new(AccountType::MerchantWallet).with_account_id(gl_m1),
    ));
    post_entry(
        &mut tx,
        &reclass,
        &PostOptions::new(base_ctx)
            .with_required_currency()
            .with_required_wallet_binding()
            .with_purpose(PostingPurpose::HistoricalCorrection),
    )
    .await
    .expect("historical correction may debit archived account of same owner");

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn idempotency_replay_rejects_different_pinned_wallet_account() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let mut tx = pool.begin().await.expect("begin");
    let merchant = insert_merchant(&mut tx, "idem").await;
    let owner = merchant.to_string();
    let (treasury, _, _, _) = ensure_base_accounts(&mut tx, CURRENCY).await;
    let gl1 = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        CURRENCY,
        "ACTIVE",
        4,
    )
    .await;
    let _w1 = insert_wallet(&mut tx, merchant, gl1, CURRENCY, "W1", "ACTIVE").await;
    let gl2 = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        CURRENCY,
        "ACTIVE",
        4,
    )
    .await;
    let _w2 = insert_wallet(&mut tx, merchant, gl2, CURRENCY, "W2", "ACTIVE").await;

    let ref_id = format!("fi-idem-{}", Uuid::now_v7());
    let mk = |gl: Uuid| {
        JournalTemplate::new("ADJUSTMENT", &ref_id, "Idem test", CURRENCY)
            .with_line(LedgerLineTemplate::debit(
                dec("12.0000"),
                AccountSelector::new(AccountType::Treasury).with_account_id(treasury),
            ))
            .with_line(LedgerLineTemplate::credit(
                dec("12.0000"),
                AccountSelector::new(AccountType::MerchantWallet).with_account_id(gl),
            ))
    };
    let opts = PostOptions::new(
        PostContext::new()
            .with_merchant(merchant)
            .with_currency(CURRENCY),
    )
    .with_required_currency()
    .with_required_wallet_binding();

    let first = post_entry(&mut tx, &mk(gl1), &opts)
        .await
        .expect("first post");
    assert!(!first.idempotent);
    let replay = post_entry(&mut tx, &mk(gl1), &opts)
        .await
        .expect("exact replay");
    assert!(replay.idempotent);
    assert_eq!(first.entry.id, replay.entry.id);

    let tampered = post_entry(&mut tx, &mk(gl2), &opts)
        .await
        .expect_err("different account on same ref_id must fail");
    assert_eq!(tampered.code(), "LEDGER_IDEMPOTENCY_PAYLOAD_MISMATCH");

    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn multi_wallet_ten_wallets_and_concurrent_postings_isolate_cleanly() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let ccy = "XFC";
    let mut tx = pool.begin().await.expect("begin");
    let merchant = insert_merchant(&mut tx, "conc").await;
    let owner = merchant.to_string();
    let treasury: Uuid = match sqlx::query_scalar(
        "SELECT id FROM gl_accounts WHERE account_type = 'TREASURY' AND currency = $1 AND owner_id IS NULL LIMIT 1",
    )
    .bind(ccy)
    .fetch_optional(&mut *tx)
    .await
    .expect("lookup treasury")
    {
        Some(id) => id,
        None => insert_gl(&mut tx, AccountType::Treasury, None, ccy, "ACTIVE", 16).await,
    };
    let mut gls = Vec::new();
    for i in 0..10 {
        let gl = insert_gl(
            &mut tx,
            AccountType::MerchantWallet,
            Some(&owner),
            ccy,
            "ACTIVE",
            16,
        )
        .await;
        insert_wallet(&mut tx, merchant, gl, ccy, &format!("Wallet {i}"), "ACTIVE").await;
        gls.push(gl);
    }
    tx.commit().await.expect("commit setup");

    // 50 concurrent postings across 10 wallets sharing one cold AccountCache (5 per wallet * 10.0000 = 50.0000).
    let cache = Arc::new(AccountCache::new());
    let mut tasks = Vec::new();
    for round in 0..50usize {
        let pool = pool.clone();
        let cache = Arc::clone(&cache);
        let target_gl = gls[round % 10];
        let ref_id = format!("fi-conc-{round}-{}", Uuid::now_v7());
        tasks.push(tokio::spawn(async move {
            let mut tx = pool.begin().await.expect("begin");
            let tpl = JournalTemplate::new("ADJUSTMENT", ref_id, "Concurrent credit", ccy)
                .with_line(LedgerLineTemplate::debit(
                    dec("10.0000"),
                    AccountSelector::new(AccountType::Treasury).with_account_id(treasury),
                ))
                .with_line(LedgerLineTemplate::credit(
                    dec("10.0000"),
                    AccountSelector::new(AccountType::MerchantWallet).with_account_id(target_gl),
                ));
            let opts = PostOptions::new(
                PostContext::new()
                    .with_merchant(merchant)
                    .with_currency(ccy),
            )
            .with_cache(&cache)
            .with_required_currency()
            .with_required_wallet_binding();
            post_entry(&mut tx, &tpl, &opts)
                .await
                .expect("concurrent post");
            tx.commit().await.expect("commit");
        }));
    }
    for task in tasks {
        task.await.expect("join");
    }

    let mut conn = pool.acquire().await.expect("conn");
    for (idx, gl) in gls.iter().enumerate() {
        let bal = wallet_ledger_balance(&mut conn, *gl).await.unwrap();
        assert_eq!(bal, dec("50.0000"), "wallet {idx} drifted");
    }

    // Scoped audit for this merchant must report zero findings!
    let report = run_read_only_audit(
        &pool,
        &AuditFilter {
            execution_plane: "LIVE".to_owned(),
            mode: Some(AuditMode::Scoped),
            merchant_id: Some(merchant),
            currency: Some(ccy.to_owned()),
            ..AuditFilter::default()
        },
    )
    .await
    .expect("scoped audit");
    assert!(
        report.findings.is_empty(),
        "unexpected findings: {:?}",
        report.findings
    );
}

#[tokio::test]
async fn audit_detects_mismatched_wallet_posting_and_scoped_run_preserves_open_findings() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let ccy = "XFA";
    let mut tx = pool.begin().await.expect("begin");
    let merchant = insert_merchant(&mut tx, "audit").await;
    let owner = merchant.to_string();
    let treasury: Uuid = match sqlx::query_scalar(
        "SELECT id FROM gl_accounts WHERE account_type = 'TREASURY' AND currency = $1 AND owner_id IS NULL LIMIT 1",
    )
    .bind(ccy)
    .fetch_optional(&mut *tx)
    .await
    .expect("lookup treasury")
    {
        Some(id) => id,
        None => insert_gl(&mut tx, AccountType::Treasury, None, ccy, "ACTIVE", 4).await,
    };
    let gl_intended = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        ccy,
        "ACTIVE",
        4,
    )
    .await;
    let wallet_intended =
        insert_wallet(&mut tx, merchant, gl_intended, ccy, "Intended", "ACTIVE").await;
    let gl_orphan = insert_gl(
        &mut tx,
        AccountType::MerchantWallet,
        Some(&owner),
        ccy,
        "ACTIVE",
        4,
    )
    .await;

    sqlx::query("INSERT INTO currencies (code) VALUES ($1) ON CONFLICT (code) DO NOTHING")
        .bind(ccy)
        .execute(&mut *tx)
        .await
        .expect("insert currency");
    let user_id: Uuid = sqlx::query_scalar("SELECT id FROM users ORDER BY created_at ASC LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .expect("fetch user");
    // Seed minimum dependency chain for payment_attempts: application, rail, gateway, credential_set,
    // gateway_version, commission_profile, rail_route, link, attempt_group.
    let app_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO applications (id, updated_at, merchant_id, name, status, assigned_wallet_id)
         VALUES ($1, now(), $2, 'Audit App', 'ACTIVE', $3)",
    )
    .bind(app_id)
    .bind(merchant)
    .bind(wallet_intended)
    .execute(&mut *tx)
    .await
    .expect("insert application");
    let rail_code = format!("FI_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let rail_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO rails (id, updated_at, code, name_en, name_ar, collection_mode, capabilities)
         VALUES ($1, now(), $2, 'FI Rail', 'FI Rail', 'OTP_PULL', '{}'::jsonb)",
    )
    .bind(rail_id)
    .bind(&rail_code)
    .execute(&mut *tx)
    .await
    .expect("insert rail");
    let gateway_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gateways (id, updated_at, code, name, operator, aliases, kind, provider_family, provider_source, provider_environment, provenance)
         VALUES ($1, now(), $2, 'FI GW', 'FI Op', '[]'::jsonb, 'DIRECT', 'CUSTOM', 'OFFICIAL_PROVIDER', 'PRODUCTION', 'MANUAL')",
    )
    .bind(gateway_id)
    .bind(format!("FGW_{}", &Uuid::new_v4().simple().to_string()[..8]))
    .execute(&mut *tx)
    .await
    .expect("insert gateway");
    let cred_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO credential_sets (id, updated_at, gateway_id, env, owner_type, settlement_target, entries_ciphertext)
         VALUES ($1, now(), $2, 'LIVE', 'PLATFORM', 'PLATFORM_CLEARING', '{}'::jsonb)",
    )
    .bind(cred_id)
    .bind(gateway_id)
    .execute(&mut *tx)
    .await
    .expect("insert credential_set");
    let gv_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gateway_versions (id, gateway_id, version_number, snapshot_ciphertext, content_hash, created_by)
         VALUES ($1, $2, 1, 'cipher', $3, $4)",
    )
    .bind(gv_id)
    .bind(gateway_id)
    .bind(format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()))
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .expect("insert gateway_version");
    let cp_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO commission_profiles (id, updated_at, rail_code, calc_type, fee_bearer_default, rounding_mode, effective_from)
         VALUES ($1, now(), $2, 'PERCENTAGE', 'MERCHANT_ABSORBS', 'HALF_UP', now())",
    )
    .bind(cp_id)
    .bind(&rail_code)
    .execute(&mut *tx)
    .await
    .expect("insert commission_profile");
    let route_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO rail_routes (id, updated_at, rail_id, gateway_id, credential_policy, cost_model, mismatch_policy, scope, provider_source, provider_environment)
         VALUES ($1, now(), $2, $3, 'PLATFORM', '{}'::jsonb, '{}'::jsonb, '{}'::jsonb, 'OFFICIAL_PROVIDER', 'PRODUCTION')",
    )
    .bind(route_id)
    .bind(rail_id)
    .bind(gateway_id)
    .execute(&mut *tx)
    .await
    .expect("insert route");
    let link_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO payment_links (id, updated_at, key, application_id, wallet_id, amount, currency, fee_bearer, state)
         VALUES ($1, now(), $2, $3, $4, 25.0000, $5, 'MERCHANT_ABSORBS', 'PENDING')",
    )
    .bind(link_id)
    .bind(format!("fi-lk-{}", Uuid::now_v7().simple()))
    .bind(app_id)
    .bind(wallet_intended)
    .bind(ccy)
    .execute(&mut *tx)
    .await
    .expect("insert link");
    let group_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO attempt_groups (id, updated_at, link_id, customer_fingerprint)
         VALUES ($1, now(), $2, $3)",
    )
    .bind(group_id)
    .bind(link_id)
    .bind(format!(
        "{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    ))
    .execute(&mut *tx)
    .await
    .expect("insert attempt_group");

    // Deliberately post a balanced journal entry crediting the WRONG orphan GL account.
    let tpl = JournalTemplate::new(
        "PAYMENT_ATTEMPT",
        format!("fi-bad-{}", Uuid::now_v7()),
        "Simulated historical bug",
        ccy,
    )
    .with_line(LedgerLineTemplate::debit(
        dec("24.2500"),
        AccountSelector::new(AccountType::Treasury).with_account_id(treasury),
    ))
    .with_line(LedgerLineTemplate::credit(
        dec("24.2500"),
        AccountSelector::new(AccountType::MerchantWallet).with_account_id(gl_orphan),
    ));
    let posted = post_entry(
        &mut tx,
        &tpl,
        &PostOptions::new(
            PostContext::new()
                .with_merchant(merchant)
                .with_currency(ccy),
        )
        .with_required_currency(),
    )
    .await
    .expect("historical bug entry");

    let attempt_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO payment_attempts
            (id, updated_at, reference, merchant_id, application_id, link_id, attempt_group_id,
             wallet_id, wallet_gl_account_id, rail_id, route_id, credential_set_id,
             gateway_version_id, commission_profile_id, env, mode, status, requested_amount,
             surcharge_amount, total_charged_amount, platform_commission_amount, net_merchant_amount,
             currency, fee_bearer, settlement_target, customer_fields_masked, context_ciphertext,
             expires_at, grace_expires_at, provider_source, provider_environment,
             ledger_entry_id, terminal_at)
         VALUES ($1, now(), $2, $3, $4, $5, $6,
                 $7, $8, $9, $10, $11,
                 $12, $13, 'LIVE', 'OTP_PULL', 'SUCCEEDED', 25.0000,
                 0.0000, 25.0000, 0.7500, 24.2500,
                 $14, 'MERCHANT_ABSORBS', 'PLATFORM_CLEARING', '{}'::jsonb, 'cipher',
                 now() + interval '1 hour', now() + interval '2 hours', 'OFFICIAL_PROVIDER', 'PRODUCTION',
                 $15, now())",
    )
    .bind(attempt_id)
    .bind(format!(
        "PA-FI-{}",
        attempt_id.simple().to_string()[..10].to_uppercase()
    ))
    .bind(merchant)
    .bind(app_id)
    .bind(link_id)
    .bind(group_id)
    .bind(wallet_intended)
    .bind(gl_intended)
    .bind(rail_id)
    .bind(route_id)
    .bind(cred_id)
    .bind(gv_id)
    .bind(cp_id)
    .bind(ccy)
    .bind(posted.entry.id)
    .execute(&mut *tx)
    .await
    .expect("insert attempt");
    tx.commit().await.expect("commit defect fixture");

    // 1. Single-attempt verification must flag ACCOUNT_MISMATCH.
    let mut conn = pool.acquire().await.expect("conn");
    let verification = verify_attempt_wallet_posting(&mut conn, attempt_id)
        .await
        .expect("verify")
        .expect("some verification");
    assert_eq!(verification.status, "ACCOUNT_MISMATCH");
    assert_eq!(
        verification.intended_wallet_gl_account_id,
        Some(gl_intended)
    );
    assert_eq!(verification.actual_credited_gl_account_id, Some(gl_orphan));
    assert_eq!(verification.posted_credit_to_intended_wallet, "0.0000");
    assert_eq!(verification.credit_to_other_gl_account, "24.2500");

    // 2. Scoped audit detects BOTH PAYMENT_WALLET_ACCOUNT_MISMATCH and WALLET_ORPHAN_GL_ACTIVE.
    let report = run_read_only_audit(
        &pool,
        &AuditFilter {
            execution_plane: "LIVE".to_owned(),
            mode: Some(AuditMode::Scoped),
            merchant_id: Some(merchant),
            currency: Some(ccy.to_owned()),
            ..AuditFilter::default()
        },
    )
    .await
    .expect("audit");
    assert!(report
        .findings
        .iter()
        .any(|f| f.code == codes::PAYMENT_WALLET_ACCOUNT_MISMATCH));
    assert!(report
        .findings
        .iter()
        .any(|f| f.code == codes::WALLET_ORPHAN_GL_ACTIVE));
    persist_audit_run(&pool, &report, None)
        .await
        .expect("persist scoped audit");

    // 3. A different merchant's SCOPED clean run must NOT clear the OPEN finding above!
    let other_merchant = Uuid::now_v7();
    let clean_scoped = run_read_only_audit(
        &pool,
        &AuditFilter {
            execution_plane: "LIVE".to_owned(),
            mode: Some(AuditMode::Scoped),
            merchant_id: Some(other_merchant),
            ..AuditFilter::default()
        },
    )
    .await
    .expect("clean scoped");
    persist_audit_run(&pool, &clean_scoped, None)
        .await
        .expect("persist clean scoped");
    let open_still: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM financial_integrity_findings
          WHERE source_entity_id = $1 AND code = $2 AND status = 'OPEN'",
    )
    .bind(attempt_id.to_string())
    .bind(codes::PAYMENT_WALLET_ACCOUNT_MISMATCH)
    .fetch_one(&pool)
    .await
    .expect("count open");
    assert_eq!(
        open_still, 1,
        "scoped clean run must never clear unrelated OPEN finding"
    );
}
