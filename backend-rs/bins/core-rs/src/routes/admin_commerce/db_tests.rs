//! DB-gated tests of the admin commerce read routes (schema 46).
//!
//! Each test creates a private merchant graph, exercises a list and a detail (where TS has one),
//! checks filters/pagination/redaction/404 and always deletes its rows. PostgreSQL unreachable →
//! the test prints a skip line and returns.

#![cfg(test)]

use serde_json::Value;
use uuid::Uuid;

use super::test_support;
use super::{applications, catalog, merchants, transactions, wallets};

fn ok<T>(context: &str, result: Result<T, pg_http::ApiError>) -> Result<T, String> {
    result.map_err(|error| {
        format!(
            "{context}: {} {} {}",
            error.status, error.code, error.message
        )
    })
}

fn rows(value: &Value, key: &str) -> Vec<Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn number(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(-1)
}

/// Error-returning assertions: a failure unwinds through `with_fixture` so the rows are deleted
/// even when an expectation is wrong (a panic would skip the cleanup).
macro_rules! check {
    ($condition:expr $(,)?) => {{
        if !$condition {
            return Err(format!("assertion failed: {}", stringify!($condition)));
        }
    }};
    ($condition:expr, $message:expr $(,)?) => {{
        if !$condition {
            return Err(format!("{}: {}", $message, stringify!($condition)));
        }
    }};
}

macro_rules! check_eq {
    ($left:expr, $right:expr $(,)?) => {{
        let left = $left;
        let right = $right;
        if left != right {
            return Err(format!(
                "assertion failed: {} == {}\n  left: {left:?}\n right: {right:?}",
                stringify!($left),
                stringify!($right)
            ));
        }
    }};
}

#[tokio::test]
async fn merchants_list_and_detail() {
    let outcome = test_support::with_fixture("merchants", |pool, fixture| async move {
        let reader = test_support::staff("OPERATOR", &["merchant:read"]);
        let query = format!("search={}", fixture.unique);

        let list = ok(
            "merchant list",
            merchants::list(&pool, Some(&reader), &query).await,
        )?;
        check_eq!(number(&list, "total"), 1);
        let merchant = rows(&list, "merchants")
            .into_iter()
            .next()
            .ok_or("merchant row missing")?;
        check_eq!(
            test_support::text(&merchant, "id"),
            fixture.merchant.to_string()
        );
        check_eq!(test_support::text(&merchant, "country"), "LY");
        check!(
            merchant.get("riskTier").is_none(),
            "support-level redaction"
        );
        let redacted = rows(&merchant, "redactedFields");
        check!(redacted.iter().any(|value| value == "riskTier"));
        check!(redacted
            .iter()
            .any(|value| value == "payoutBankDetailsJson"));

        // A non-empty page carries the filtered total; an out-of-range page has no rows and
        // falls back to the count statement.
        let wide = ok(
            "merchant list wide",
            merchants::list(&pool, Some(&reader), "page=1&pageSize=25").await,
        )?;
        let direct_merchants: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM merchants")
            .fetch_one(&pool)
            .await
            .map_err(|error| format!("direct merchants: {error}"))?;
        check!(direct_merchants >= 1, "the scratch database seeds merchants");
        check_eq!(number(&wide, "total"), direct_merchants);
        let beyond = ok(
            "merchant list beyond",
            merchants::list(&pool, Some(&reader), "page=100000&pageSize=25").await,
        )?;
        check_eq!(number(&beyond, "total"), direct_merchants);
        check_eq!(rows(&beyond, "merchants").len(), 0);

        let full = test_support::staff("GATEWAY_ADMIN", &["*"]);
        let list = ok(
            "merchant list full",
            merchants::list(&pool, Some(&full), &query).await,
        )?;
        let merchant = rows(&list, "merchants")
            .into_iter()
            .next()
            .ok_or("merchant row missing")?;
        check_eq!(test_support::text(&merchant, "riskTier"), "HIGH");
        check_eq!(
            test_support::text(&merchant, "taxId"),
            format!("TAX-{}", fixture.unique)
        );
        check_eq!(number(&merchant, "walletCount"), 1);
        check_eq!(number(&merchant, "applicationCount"), 3);
        check_eq!(number(&merchant, "tokenCount"), 1);
        check!(merchant
            .get("latestJoinRequest")
            .is_some_and(Value::is_null));
        check_eq!(number(&merchant, "pendingApprovalCount"), 0);

        let detail = ok(
            "merchant detail",
            merchants::detail(&pool, Some(&full), &fixture.merchant.to_string()).await,
        )?;
        let merchant = detail.get("merchant").ok_or("merchant key")?;
        check_eq!(rows(merchant, "applications").len(), 3);
        check_eq!(rows(merchant, "wallets").len(), 1);
        check_eq!(rows(merchant, "users").len(), 0);
        let balance = merchant.get("walletBalance").ok_or("walletBalance")?;
        check_eq!(test_support::text(balance, "balance"), "25.0000");
        // The helper reads the wallets and their natural-sign shard sums in one statement.
        let direct_total: String = sqlx::query_scalar(
            "SELECT COALESCE(sum(
                        CASE WHEN g.account_type::text IN
                                  ('TREASURY','GATEWAY_CLEARING','COMMISSION_RECEIVABLE',
                                   'PROVIDER_FEE_EXPENSE','GATEWAY_FEE_EXPENSE')
                             THEN 1 ELSE -1 END
                        * COALESCE((SELECT sum(sh.current_balance) FROM gl_account_shards sh
                                     WHERE sh.gl_account_id = w.gl_account_id), 0)
                    ), 0)::numeric(18,4)::text
               FROM wallets w JOIN gl_accounts g ON g.id = w.gl_account_id
              WHERE w.merchant_id = $1 AND w.currency = 'LYD'",
        )
        .bind(fixture.merchant)
        .fetch_one(&pool)
        .await
        .map_err(|error| format!("direct wallet total: {error}"))?;
        check_eq!(test_support::text(balance, "balance"), direct_total.clone());
        let by_currency = balance
            .get("byCurrency")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        check_eq!(by_currency.len(), 1);
        check_eq!(test_support::text(&by_currency[0], "currency"), "LYD");
        check_eq!(test_support::text(&by_currency[0], "balance"), direct_total);
        check_eq!(rows(merchant, "fieldHistory").len(), 0);
        check_eq!(number(merchant, "openDisputes"), 0);
        check_eq!(number(merchant, "pendingCashouts"), 1);
        // Both queue counters come from one statement; compare them with direct SQL.
        let (direct_disputes, direct_cashouts): (i64, i64) = sqlx::query_as(
            "SELECT
                (SELECT count(*) FROM disputes d
                   JOIN payment_attempts pa ON pa.id = d.attempt_id
                  WHERE pa.merchant_id = $1
                    AND d.status::text IN ('OPENED', 'EVIDENCE_REQUESTED', 'EVIDENCE_SUBMITTED')),
                (SELECT count(*) FROM cashout_requests
                  WHERE merchant_id = $1 AND state::text IN ('PENDING', 'PROCESSING'))",
        )
        .bind(fixture.merchant)
        .fetch_one(&pool)
        .await
        .map_err(|error| format!("direct merchant counters: {error}"))?;
        check_eq!(number(merchant, "openDisputes"), direct_disputes);
        check_eq!(number(merchant, "pendingCashouts"), direct_cashouts);
        check_eq!(direct_cashouts, 1);

        // A merchant with a join request: `joinRequests[].onboardingChannel` is the
        // `"OnboardingChannel"` enum column and must be read as text (it answered 500 before).
        let join_id = Uuid::new_v4();
        let inserted = sqlx::query(
            "INSERT INTO join_requests (id, created_at, updated_at, merchant_id, \
                submitted_by_user_id, status, onboarding_channel, sla_due_at, proposed_risk_tier, four_eyes_required, \
                four_eyes_reasons, profile_json) \
             VALUES ($1, now(), now(), $2, (SELECT id FROM users ORDER BY created_at LIMIT 1), \
                'DRAFT', 'ADMIN_ASSISTED', now(), 'STANDARD', \
                false, '[]'::jsonb, '{}'::jsonb)",
        )
        .bind(join_id)
        .bind(fixture.merchant)
        .execute(&pool)
        .await;
        let with_join = merchants::detail(&pool, Some(&full), &fixture.merchant.to_string()).await;
        let _ = sqlx::query("DELETE FROM join_requests WHERE id = $1")
            .bind(join_id)
            .execute(&pool)
            .await;
        inserted.map_err(|error| format!("insert join request: {error}"))?;
        let with_join = ok("merchant detail with a join request", with_join)?;
        let joins = rows(
            with_join.get("merchant").ok_or("merchant key")?,
            "joinRequests",
        );
        check_eq!(joins.len(), 1);
        check_eq!(
            test_support::text(&joins[0], "onboardingChannel"),
            "ADMIN_ASSISTED"
        );

        // The list's pending-approval count and latest join request come from one UNION ALL.
        let approval_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO approval_requests (id, updated_at, subject_type, subject_id, \
             payload_diff_json, maker_reason, mode, base_version, maker_user_id, state, expires_at) \
             VALUES ($1, now(), 'MERCHANT', $2, '{\"kind\":\"SUSPEND\"}'::jsonb, 'list extras', \
             'STANDARD', 1, $3, 'PENDING_REVIEW', now() + interval '7 days')",
        )
        .bind(approval_id)
        .bind(fixture.merchant.to_string())
        .bind(fixture.user)
        .execute(&pool)
        .await
        .map_err(|error| format!("insert pending approval: {error}"))?;
        let join_again = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO join_requests (id, created_at, updated_at, merchant_id, \
                submitted_by_user_id, status, onboarding_channel, sla_due_at, proposed_risk_tier, \
                four_eyes_required, four_eyes_reasons, profile_json) \
             VALUES ($1, now(), now(), $2, (SELECT id FROM users ORDER BY created_at LIMIT 1), \
                'DRAFT', 'ADMIN_ASSISTED', now(), 'STANDARD', false, '[]'::jsonb, '{}'::jsonb)",
        )
        .bind(join_again)
        .bind(fixture.merchant)
        .execute(&pool)
        .await
        .map_err(|error| format!("insert list join request: {error}"))?;
        let list_extras = ok(
            "merchant list extras",
            merchants::list(&pool, Some(&full), &format!("search={}", fixture.unique)).await,
        )?;
        let merchant_row = rows(&list_extras, "merchants")
            .into_iter()
            .next()
            .ok_or("merchant row with extras")?;
        let direct_pending: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM approval_requests
              WHERE subject_type = 'MERCHANT' AND state::text = 'PENDING_REVIEW'
                AND subject_id = $1",
        )
        .bind(fixture.merchant.to_string())
        .fetch_one(&pool)
        .await
        .map_err(|error| format!("direct pending approvals: {error}"))?;
        check_eq!(direct_pending, 1);
        check_eq!(number(&merchant_row, "pendingApprovalCount"), direct_pending);
        let latest = merchant_row
            .get("latestJoinRequest")
            .ok_or("latestJoinRequest")?;
        check_eq!(test_support::text(latest, "id"), join_again.to_string());
        check_eq!(test_support::text(latest, "status"), "DRAFT");
        let _ = sqlx::query("DELETE FROM join_requests WHERE id = $1")
            .bind(join_again)
            .execute(&pool)
            .await;
        let _ = sqlx::query("DELETE FROM approval_requests WHERE id = $1")
            .bind(approval_id)
            .execute(&pool)
            .await;

        let missing = merchants::detail(&pool, Some(&full), &Uuid::new_v4().to_string())
            .await
            .expect_err("missing merchant");
        check_eq!(missing.status, 404);
        check_eq!(missing.code, "MERCHANT_NOT_FOUND");
        let invalid = merchants::detail(&pool, Some(&full), "not-a-uuid")
            .await
            .expect_err("invalid merchant id");
        check_eq!(invalid.status, 400);
        check_eq!(invalid.code, "INVALID_BODY");
        Ok(())
    })
    .await;
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

#[tokio::test]
async fn applications_list_pagination_and_detail() {
    let outcome = test_support::with_fixture("applications", |pool, fixture| async move {
        let reader = test_support::staff("OPERATOR", &["merchant:read"]);
        let query = format!(
            "merchantId={}&status=ACTIVE&search={}",
            fixture.merchant, fixture.unique
        );
        let list = ok(
            "application list",
            applications::list(&pool, Some(&reader), &query).await,
        )?;
        check_eq!(number(&list, "total"), 3);
        // A non-empty page carries the filtered total; an out-of-range page has no rows and
        // falls back to the count statement.
        let wide = ok(
            "application list wide",
            applications::list(&pool, Some(&reader), "page=1&pageSize=25").await,
        )?;
        let direct_applications: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM applications")
                .fetch_one(&pool)
                .await
                .map_err(|error| format!("direct applications: {error}"))?;
        check!(
            direct_applications >= 3,
            "the fixture creates three applications"
        );
        check_eq!(number(&wide, "total"), direct_applications);
        let beyond = ok(
            "application list beyond",
            applications::list(&pool, Some(&reader), "page=100000&pageSize=25").await,
        )?;
        check_eq!(number(&beyond, "total"), direct_applications);
        check_eq!(rows(&beyond, "applications").len(), 0);
        let application = rows(&list, "applications")
            .into_iter()
            .find(|row| test_support::text(row, "id") == fixture.application.to_string())
            .ok_or("fixture application row")?;
        check_eq!(
            test_support::text(&application, "expectedMonthlyVolume"),
            "1234.5000"
        );
        check_eq!(rows(&application, "redirectDomains").len(), 0);
        check_eq!(
            test_support::text(&application, "railWhitelistMode"),
            "NONE"
        );
        check_eq!(number(&application, "accessTokenCount"), 1);
        check_eq!(number(&application, "tokenActiveCount"), 1);
        check_eq!(number(&application, "tokenIpRestrictedCount"), 1);
        check_eq!(number(&application, "tokenCidrCount"), 1);
        check_eq!(number(&application, "paymentLinkCount"), 1);
        check_eq!(number(&application, "posTerminalCount"), 1);
        let redacted = rows(&application, "redactedFields");
        check_eq!(redacted.len(), 1);
        check!(redacted.iter().any(|value| value == "redirectDomains"));

        let support = test_support::staff("SUPPORT", &["merchant:read"]);
        let support_view = ok(
            "application list support",
            applications::list(
                &pool,
                Some(&support),
                &format!("merchantId={}&search={}", fixture.merchant, fixture.unique),
            )
            .await,
        )?;
        let support_row = rows(&support_view, "applications")
            .into_iter()
            .next()
            .ok_or("support application row")?;
        check!(support_row
            .get("expectedMonthlyVolume")
            .is_some_and(Value::is_null));
        check_eq!(rows(&support_row, "redactedFields").len(), 2);

        let page = format!(
            "merchantId={}&search={}&page=1&pageSize=2",
            fixture.merchant, fixture.unique
        );
        let first = ok(
            "application page 1",
            applications::list(&pool, Some(&reader), &page).await,
        )?;
        check_eq!(number(&first, "total"), 3);
        check_eq!(rows(&first, "applications").len(), 2);
        check!(
            first.get("nextCursor").is_some(),
            "full page carries a cursor"
        );
        let second_query = format!(
            "merchantId={}&search={}&page=2&pageSize=2",
            fixture.merchant, fixture.unique
        );
        let second = ok(
            "application page 2",
            applications::list(&pool, Some(&reader), &second_query).await,
        )?;
        check_eq!(rows(&second, "applications").len(), 1);

        let full = test_support::staff("GATEWAY_ADMIN", &["*"]);
        let detail = ok(
            "application detail",
            applications::detail(&pool, Some(&full), &fixture.application.to_string()).await,
        )?;
        let application = detail.get("application").ok_or("application key")?;
        check_eq!(
            test_support::text(application, "expectedMonthlyVolume"),
            "1234.5000"
        );
        check_eq!(rows(application, "accessTokens").len(), 1);
        let token = rows(application, "accessTokens")
            .into_iter()
            .next()
            .ok_or("token")?;
        check_eq!(test_support::text(&token, "status"), "ACTIVE");
        check_eq!(rows(&token, "cidrs").len(), 1);
        // The merged token statement must return the same allow-list as a direct read.
        let token_id = test_support::text(&token, "id");
        let direct_cidrs: Vec<String> = sqlx::query_scalar(
            "SELECT cidr FROM access_token_ips WHERE token_id = $1::uuid ORDER BY cidr",
        )
        .bind(&token_id)
        .fetch_all(&pool)
        .await
        .map_err(|error| format!("direct token cidrs: {error}"))?;
        let reported: Vec<String> = rows(&token, "cidrs")
            .into_iter()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect();
        check_eq!(reported, direct_cidrs);
        check_eq!(rows(application, "paymentLinks").len(), 1);
        check_eq!(rows(application, "posTerminals").len(), 1);
        check_eq!(rows(application, "pendingApprovals").len(), 0);

        let missing = applications::detail(&pool, Some(&full), &Uuid::new_v4().to_string())
            .await
            .expect_err("missing application");
        check_eq!(missing.status, 404);
        check_eq!(missing.code, "APPLICATION_NOT_FOUND");
        Ok(())
    })
    .await;
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

#[tokio::test]
async fn wallets_list_and_detail() {
    let outcome = test_support::with_fixture("wallets", |pool, fixture| async move {
        let reader = test_support::staff("OPERATOR", &["merchant:read"]);
        let query = format!("merchantId={}", fixture.merchant);
        let list = ok(
            "wallet list",
            wallets::list(&pool, Some(&reader), &query).await,
        )?;
        check_eq!(number(&list, "total"), 1);
        // A non-empty page carries the filtered total; an out-of-range page has no rows and
        // falls back to the count statement.
        let wide = ok(
            "wallet list wide",
            wallets::list(&pool, Some(&reader), "page=1&pageSize=25").await,
        )?;
        let direct_wallets: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM wallets")
            .fetch_one(&pool)
            .await
            .map_err(|error| format!("direct wallets: {error}"))?;
        check!(direct_wallets >= 1, "the scratch database seeds wallets");
        check_eq!(number(&wide, "total"), direct_wallets);
        let beyond = ok(
            "wallet list beyond",
            wallets::list(&pool, Some(&reader), "page=100000&pageSize=25").await,
        )?;
        check_eq!(number(&beyond, "total"), direct_wallets);
        check_eq!(rows(&beyond, "wallets").len(), 0);
        let wallet = rows(&list, "wallets")
            .into_iter()
            .next()
            .ok_or("wallet row")?;
        check_eq!(
            test_support::text(&wallet, "id"),
            fixture.wallet.to_string()
        );
        check!(wallet.get("liveBalance").is_some_and(Value::is_null));
        check!(wallet.get("checkpointBalance").is_some_and(Value::is_null));
        check_eq!(number(&wallet, "pendingCashoutCount"), 1);
        check_eq!(number(&wallet, "applicationCount"), 3);

        let full = test_support::staff("FINANCE", &["finance:read"]);
        let list = ok(
            "wallet list finance",
            wallets::list(&pool, Some(&full), &query).await,
        )?;
        let wallet = rows(&list, "wallets")
            .into_iter()
            .next()
            .ok_or("wallet row")?;
        check_eq!(test_support::text(&wallet, "liveBalance"), "25.0000");
        check_eq!(test_support::text(&wallet, "checkpointBalance"), "25.0000");
        check_eq!(rows(&wallet, "redactedFields").len(), 0);

        let detail = ok(
            "wallet detail",
            wallets::detail(&pool, Some(&full), &fixture.wallet.to_string()).await,
        )?;
        let wallet = detail.get("wallet").ok_or("wallet key")?;
        let account = wallet.get("glAccount").ok_or("glAccount")?;
        // The wallet row and its GL account share one statement; compare with direct SQL.
        let direct_gl: (Uuid, String, String, i32) = sqlx::query_as(
            "SELECT g.id, g.account_type::text, g.currency::text, g.shard_count::int
               FROM gl_accounts g JOIN wallets w ON w.gl_account_id = g.id
              WHERE w.id = $1",
        )
        .bind(fixture.wallet)
        .fetch_one(&pool)
        .await
        .map_err(|error| format!("direct gl account: {error}"))?;
        check_eq!(test_support::text(account, "id"), direct_gl.0.to_string());
        check_eq!(test_support::text(account, "accountType"), direct_gl.1);
        check_eq!(test_support::text(account, "currency"), direct_gl.2);
        check_eq!(number(account, "shardCount"), i64::from(direct_gl.3));
        check_eq!(number(account, "shardCount"), 1);
        check_eq!(test_support::text(account, "checkpointBalance"), "25.0000");
        check_eq!(test_support::text(account, "pendingLines"), "2");
        let shards = rows(wallet, "shards");
        check_eq!(shards.len(), 1);
        check_eq!(test_support::text(&shards[0], "lineSeq"), "5");
        check_eq!(test_support::text(&shards[0], "checkpointSeq"), "3");
        check_eq!(test_support::text(&shards[0], "pendingLines"), "2");
        check_eq!(test_support::text(&shards[0], "currentBalance"), "-25.0000");
        check_eq!(rows(wallet, "applications").len(), 3);
        check_eq!(rows(wallet, "cashouts").len(), 1);
        check_eq!(rows(wallet, "pendingApprovals").len(), 1);
        check_eq!(
            test_support::text(&rows(wallet, "pendingApprovals")[0], "state"),
            "PENDING_REVIEW"
        );

        let missing = wallets::detail(&pool, Some(&full), &Uuid::new_v4().to_string())
            .await
            .expect_err("missing wallet");
        check_eq!(missing.status, 404);
        check_eq!(missing.code, "WALLET_NOT_FOUND");
        Ok(())
    })
    .await;
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

#[tokio::test]
async fn transactions_list_and_attempt_detail() {
    let outcome = test_support::with_fixture("transactions", |pool, fixture| async move {
        let reader = test_support::staff("OPERATOR", &["attempt:read"]);
        let query = format!("merchantId={}&status=UNKNOWN", fixture.merchant);
        let list = ok(
            "transaction list",
            transactions::list(&pool, Some(&reader), &query).await,
        )?;
        check_eq!(number(&list, "total"), 1);
        // A non-empty page carries the filtered total; an out-of-range page has no rows and
        // falls back to the count statement.
        let wide = ok(
            "transaction list wide",
            transactions::list(&pool, Some(&reader), "page=1&pageSize=25").await,
        )?;
        let direct_transactions: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM payment_attempts")
                .fetch_one(&pool)
                .await
                .map_err(|error| format!("direct transactions: {error}"))?;
        check!(direct_transactions >= 1, "the fixture creates an attempt");
        check_eq!(number(&wide, "total"), direct_transactions);
        let beyond = ok(
            "transaction list beyond",
            transactions::list(&pool, Some(&reader), "page=100000&pageSize=25").await,
        )?;
        check_eq!(number(&beyond, "total"), direct_transactions);
        check_eq!(rows(&beyond, "transactions").len(), 0);
        let attempt = rows(&list, "transactions")
            .into_iter()
            .next()
            .ok_or("transaction row")?;
        check_eq!(
            test_support::text(&attempt, "id"),
            fixture.attempt.to_string()
        );
        check_eq!(test_support::text(&attempt, "status"), "UNKNOWN");
        check_eq!(test_support::text(&attempt, "requestedAmount"), "150.7500");
        check_eq!(
            test_support::text(&attempt, "reference"),
            format!("ref-{}", fixture.unique)
        );
        check_eq!(
            test_support::text(&attempt, "merchantId"),
            fixture.merchant.to_string()
        );
        check_eq!(
            test_support::text(&attempt, "gatewayId"),
            fixture.gateway.to_string()
        );
        check!(attempt
            .get("hasOpenCase")
            .and_then(Value::as_bool)
            .unwrap_or(false));
        check!(attempt
            .get("inquiryEligible")
            .and_then(Value::as_bool)
            .unwrap_or(false));
        check_eq!(rows(&attempt, "redactedFields").len(), 0);

        let empty = ok(
            "transaction filter",
            transactions::list(
                &pool,
                Some(&reader),
                &format!("merchantId={}&status=FAILED", fixture.merchant),
            )
            .await,
        )?;
        check_eq!(number(&empty, "total"), 0);
        let invalid = transactions::list(
            &pool,
            Some(&reader),
            &format!("merchantId={}&status=BOGUS", fixture.merchant),
        )
        .await
        .expect_err("unknown status");
        check_eq!(invalid.status, 400);
        check_eq!(invalid.code, "INVALID_FILTER");

        let support = test_support::staff("SUPPORT", &["attempt:read"]);
        let list = ok(
            "transaction list support",
            transactions::list(&pool, Some(&support), &query).await,
        )?;
        let attempt = rows(&list, "transactions")
            .into_iter()
            .next()
            .ok_or("transaction row")?;
        check!(attempt.get("requestedAmount").is_some_and(Value::is_null));
        check_eq!(rows(&attempt, "redactedFields").len(), 5);

        let detail = ok(
            "attempt detail",
            transactions::attempt_detail(&pool, Some(&reader), &fixture.attempt.to_string()).await,
        )?;
        let attempt = detail.get("attempt").ok_or("attempt key")?;
        check_eq!(
            test_support::text(attempt, "reference"),
            format!("ref-{}", fixture.unique)
        );
        check!(attempt.get("contextCiphertext").is_none());
        check_eq!(test_support::text(attempt, "env"), "LIVE");
        check_eq!(test_support::text(attempt, "requestedAmount"), "150.7500");
        check_eq!(test_support::text(attempt, "netMerchantAmount"), "150.7500");
        check_eq!(
            test_support::text(attempt.get("link").ok_or("link")?, "id"),
            fixture.link.to_string()
        );
        check_eq!(
            test_support::text(detail.get("gateway").ok_or("gateway")?, "id"),
            fixture.gateway.to_string()
        );
        check!(detail
            .get("gatewaySupportsStatusCheck")
            .and_then(Value::as_bool)
            .unwrap_or(false));
        check!(detail
            .get("inquiryEligibility")
            .and_then(|value| value.get("eligible"))
            .and_then(Value::as_bool)
            .unwrap_or(false));
        check_eq!(rows(&detail, "stepLogs").len(), 0);
        check_eq!(rows(&detail, "inboundEvents").len(), 0);
        let group = detail.get("attemptGroup").ok_or("attemptGroup")?;
        check_eq!(rows(group, "attempts").len(), 1);
        check_eq!(number(group, "successCount"), 0);
        check_eq!(rows(&detail, "operatorCases").len(), 1);
        check_eq!(rows(&detail, "disputes").len(), 0);
        check_eq!(rows(&detail, "adjustments").len(), 0);

        let missing =
            transactions::attempt_detail(&pool, Some(&reader), &Uuid::new_v4().to_string())
                .await
                .expect_err("missing attempt");
        check_eq!(missing.status, 404);
        check_eq!(missing.code, "PAYMENT_ATTEMPT_NOT_FOUND");
        let invalid = transactions::attempt_detail(&pool, Some(&reader), "nope")
            .await
            .expect_err("invalid attempt id");
        check_eq!(invalid.status, 404);
        check_eq!(invalid.code, "PAYMENT_ATTEMPT_NOT_FOUND");
        Ok(())
    })
    .await;
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

#[tokio::test]
async fn payment_links_list_filters() {
    let outcome = test_support::with_fixture("payment-links", |pool, fixture| async move {
        let reader = test_support::staff("OPERATOR", &["merchant:read"]);
        let query = format!("applicationId={}&state=PENDING", fixture.application);
        let list = ok(
            "payment link list",
            catalog::payment_links(&pool, Some(&reader), &query).await,
        )?;
        check_eq!(number(&list, "total"), 1);
        // The page carries the filtered total; an out-of-range page has no rows and falls back
        // to the count statement.
        let wide = ok(
            "payment link list wide",
            catalog::payment_links(&pool, Some(&reader), "page=1&pageSize=25").await,
        )?;
        let direct_links: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM payment_links")
            .fetch_one(&pool)
            .await
            .map_err(|error| format!("direct payment links: {error}"))?;
        check!(direct_links >= 1, "the fixture creates a payment link");
        check_eq!(number(&wide, "total"), direct_links);
        let beyond = ok(
            "payment link list beyond",
            catalog::payment_links(&pool, Some(&reader), "page=100000&pageSize=25").await,
        )?;
        check_eq!(number(&beyond, "total"), direct_links);
        check_eq!(rows(&beyond, "paymentLinks").len(), 0);
        let link = rows(&list, "paymentLinks")
            .into_iter()
            .next()
            .ok_or("payment link row")?;
        check_eq!(test_support::text(&link, "id"), fixture.link.to_string());
        check_eq!(
            test_support::text(&link, "key"),
            format!("pl_{}", fixture.unique)
        );
        check_eq!(test_support::text(&link, "amount"), "100.5000");
        check_eq!(test_support::text(&link, "state"), "PENDING");
        check_eq!(
            test_support::text(link.get("application").ok_or("application")?, "id"),
            fixture.application.to_string()
        );
        check_eq!(
            test_support::text(link.get("merchant").ok_or("merchant")?, "id"),
            fixture.merchant.to_string()
        );
        let empty = ok(
            "payment link state filter",
            catalog::payment_links(
                &pool,
                Some(&reader),
                &format!("applicationId={}&state=CANCELLED", fixture.application),
            )
            .await,
        )?;
        check_eq!(number(&empty, "total"), 0);
        let invalid = catalog::payment_links(&pool, Some(&reader), "state=NOPE")
            .await
            .expect_err("unknown state");
        check_eq!(invalid.code, "INVALID_FILTER");
        Ok(())
    })
    .await;
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

#[tokio::test]
async fn pos_terminals_list_filters() {
    let outcome = test_support::with_fixture("pos", |pool, fixture| async move {
        let reader = test_support::staff("OPERATOR", &["merchant:read"]);
        let list = ok(
            "pos list",
            catalog::pos_terminals(
                &pool,
                Some(&reader),
                &format!("applicationId={}&status=ACTIVE", fixture.application),
            )
            .await,
        )?;
        check_eq!(number(&list, "total"), 1);
        let wide = ok(
            "pos list wide",
            catalog::pos_terminals(&pool, Some(&reader), "page=1&pageSize=25").await,
        )?;
        let direct_pos: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM pos_terminals")
            .fetch_one(&pool)
            .await
            .map_err(|error| format!("direct POS terminals: {error}"))?;
        check!(direct_pos >= 1, "the fixture creates a POS terminal");
        check_eq!(number(&wide, "total"), direct_pos);
        let beyond = ok(
            "pos list beyond",
            catalog::pos_terminals(&pool, Some(&reader), "page=100000&pageSize=25").await,
        )?;
        check_eq!(number(&beyond, "total"), direct_pos);
        check_eq!(rows(&beyond, "posTerminals").len(), 0);
        let terminal = rows(&list, "posTerminals")
            .into_iter()
            .next()
            .ok_or("pos row")?;
        check_eq!(test_support::text(&terminal, "id"), fixture.pos.to_string());
        check_eq!(number(&terminal, "screenCount"), 1);
        check!(terminal
            .get("lastActiveAt")
            .and_then(Value::as_str)
            .is_some());
        check_eq!(test_support::text(&terminal, "status"), "ACTIVE");
        let empty = ok(
            "pos status filter",
            catalog::pos_terminals(
                &pool,
                Some(&reader),
                &format!("applicationId={}&status=BLOCKED", fixture.application),
            )
            .await,
        )?;
        check_eq!(number(&empty, "total"), 0);
        let invalid = catalog::pos_terminals(&pool, Some(&reader), "status=NOPE")
            .await
            .expect_err("unknown status");
        check_eq!(invalid.code, "INVALID_FILTER");
        Ok(())
    })
    .await;
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

#[tokio::test]
async fn access_tokens_list_filters() {
    let outcome = test_support::with_fixture("tokens", |pool, fixture| async move {
        let reader = test_support::staff("OPERATOR", &["merchant:read"]);
        let list = ok(
            "token list",
            catalog::access_tokens(
                &pool,
                Some(&reader),
                &format!(
                    "applicationId={}&status=ACTIVE&env=LIVE",
                    fixture.application
                ),
            )
            .await,
        )?;
        check_eq!(number(&list, "total"), 1);
        let wide = ok(
            "token list wide",
            catalog::access_tokens(&pool, Some(&reader), "page=1&pageSize=25").await,
        )?;
        let direct_tokens: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM access_tokens")
            .fetch_one(&pool)
            .await
            .map_err(|error| format!("direct access tokens: {error}"))?;
        check!(direct_tokens >= 1, "the fixture creates an access token");
        check_eq!(number(&wide, "total"), direct_tokens);
        let beyond = ok(
            "token list beyond",
            catalog::access_tokens(&pool, Some(&reader), "page=100000&pageSize=25").await,
        )?;
        check_eq!(number(&beyond, "total"), direct_tokens);
        check_eq!(rows(&beyond, "accessTokens").len(), 0);
        let token = rows(&list, "accessTokens")
            .into_iter()
            .next()
            .ok_or("token row")?;
        check_eq!(test_support::text(&token, "id"), fixture.token.to_string());
        check_eq!(test_support::text(&token, "status"), "ACTIVE");
        check_eq!(test_support::text(&token, "env"), "LIVE");
        check_eq!(number(&token, "ipCount"), 1);
        check_eq!(rows(&token, "cidrs").len(), 1);
        check_eq!(
            test_support::text(token.get("application").ok_or("application")?, "id"),
            fixture.application.to_string()
        );
        check_eq!(
            test_support::text(token.get("merchant").ok_or("merchant")?, "id"),
            fixture.merchant.to_string()
        );
        check!(token.get("tokenHash").is_none());

        let empty = ok(
            "token revoked filter",
            catalog::access_tokens(
                &pool,
                Some(&reader),
                &format!("applicationId={}&status=REVOKED", fixture.application),
            )
            .await,
        )?;
        check_eq!(number(&empty, "total"), 0);
        let strict = catalog::access_tokens(
            &pool,
            Some(&reader),
            &format!(
                "applicationId={}&ipWhitelistEnabled=maybe",
                fixture.application
            ),
        )
        .await
        .expect_err("bad boolean");
        check_eq!(strict.code, "INVALID_FILTER");
        Ok(())
    })
    .await;
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

#[tokio::test]
async fn access_tokens_summary_matches_direct_counts() {
    let outcome = test_support::with_fixture("tokens-summary", |pool, fixture| async move {
        let summary = ok(
            "token summary",
            super::summaries::access_tokens_summary_value(&pool).await,
        )?;
        let direct: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT count(*)::bigint AS total,
                    count(*) FILTER (
                        WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())
                    )::bigint AS active,
                    count(*) FILTER (WHERE revoked_at IS NOT NULL)::bigint AS revoked,
                    count(*) FILTER (
                        WHERE revoked_at IS NULL AND expires_at <= now()
                    )::bigint AS expired,
                    count(*) FILTER (WHERE ip_whitelist_enabled)::bigint AS ip_restricted
               FROM access_tokens",
        )
        .fetch_one(&pool)
        .await
        .map_err(|error| format!("direct token counts: {error}"))?;
        let direct_cidrs: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM access_token_ips")
            .fetch_one(&pool)
            .await
            .map_err(|error| format!("direct cidr count: {error}"))?;
        check!(direct.0 >= 1, "the fixture token is counted");
        check_eq!(number(&summary, "total"), direct.0);
        check_eq!(number(&summary, "active"), direct.1);
        check_eq!(number(&summary, "revoked"), direct.2);
        check_eq!(number(&summary, "expired"), direct.3);
        check_eq!(number(&summary, "ipRestricted"), direct.4);
        check_eq!(number(&summary, "ipCidrs"), direct_cidrs);
        // The three state buckets partition the total (revoked and expired are exclusive).
        check_eq!(
            number(&summary, "active") + number(&summary, "revoked") + number(&summary, "expired"),
            number(&summary, "total")
        );
        // The fixture token is LIVE, whitelisted and holds a CIDR, so both counters see it.
        check_eq!(direct.4, 1);
        check_eq!(direct_cidrs, 1);
        let _ = fixture.application;
        Ok(())
    })
    .await;
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

#[tokio::test]
async fn assets_list_and_detail() {
    let outcome = test_support::with_fixture("assets", |pool, fixture| async move {
        let list = ok("asset list", catalog::assets(&pool).await)?;
        let asset = rows(&list, "assets")
            .into_iter()
            .find(|row| test_support::text(row, "id") == fixture.asset.to_string())
            .ok_or("created asset missing from the list")?;
        check_eq!(test_support::text(&asset, "mime"), "IMAGE_PNG");
        check_eq!(number(&asset, "sizeBytes"), 1234);

        let detail = ok(
            "asset detail",
            catalog::asset_detail(&pool, &fixture.asset.to_string()).await,
        )?;
        let asset = detail.get("asset").ok_or("asset key")?;
        check_eq!(
            test_support::text(asset, "name"),
            format!("{}.png", fixture.unique)
        );
        check!(asset.get("storageObjectId").is_some_and(Value::is_null));

        let missing = catalog::asset_detail(&pool, &Uuid::new_v4().to_string())
            .await
            .expect_err("missing asset");
        check_eq!(missing.status, 404);
        check_eq!(missing.code, "ASSET_NOT_FOUND");
        let invalid = catalog::asset_detail(&pool, "nope")
            .await
            .expect_err("invalid asset id");
        check_eq!(invalid.status, 404);
        Ok(())
    })
    .await;
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

#[tokio::test]
async fn wallets_summary_matches_direct_counts() {
    let Some(pool) = test_support::pool_or_skip().await else {
        return;
    };
    let flags = super::common::Flags {
        support: false,
        can_financial: true,
        can_sensitive: true,
        can_aml: true,
    };
    let before: (i64, i64, i64, i64) = direct_wallet_counts(&pool).await;
    let summary = super::summaries::wallets_summary_value(&pool, &flags)
        .await
        .expect("wallets summary");
    let after: (i64, i64, i64, i64) = direct_wallet_counts(&pool).await;
    let field = |key: &str| summary.get(key).and_then(Value::as_i64).unwrap_or(-1);
    for (key, low, high) in [
        ("totalWallets", before.0, after.0),
        ("activeWallets", before.1, after.1),
        ("frozenWallets", before.2, after.2),
        ("pendingCashoutWallets", before.3, after.3),
    ] {
        let value = field(key);
        assert!(
            value >= low.min(high) && value <= low.max(high),
            "{key}={value} outside the concurrent fixture range {low}..={high}"
        );
    }
    assert!(summary["totalBalanceByCurrency"].is_array());

    // The redacted view gets the distinct currencies from the same counts statement.
    let redacted_flags = super::common::Flags {
        support: false,
        can_financial: false,
        can_sensitive: false,
        can_aml: false,
    };
    let currencies_before: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT currency::text FROM wallets ORDER BY 1")
            .fetch_all(&pool)
            .await
            .expect("currencies before");
    let redacted = super::summaries::wallets_summary_value(&pool, &redacted_flags)
        .await
        .expect("redacted wallets summary");
    let currencies_after: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT currency::text FROM wallets ORDER BY 1")
            .fetch_all(&pool)
            .await
            .expect("currencies after");
    assert_eq!(
        redacted["redactedFields"],
        serde_json::json!(["totalBalanceByCurrency"])
    );
    let reported: Vec<String> = redacted["totalBalanceByCurrency"]
        .as_array()
        .expect("redacted totals array")
        .iter()
        .map(|entry| {
            assert!(entry["total"].is_null(), "redacted totals carry no amount");
            entry["currency"].as_str().unwrap_or_default().to_owned()
        })
        .collect();
    let allowed: std::collections::BTreeSet<&String> = currencies_before
        .iter()
        .chain(currencies_after.iter())
        .collect();
    for currency in &reported {
        assert!(
            allowed.contains(currency),
            "{currency} outside the direct set"
        );
    }
    for currency in &currencies_after {
        assert!(
            reported.contains(currency),
            "{currency} missing from the summary"
        );
    }
}

async fn direct_wallet_counts(pool: &sqlx::PgPool) -> (i64, i64, i64, i64) {
    let row = sqlx::query(
        "SELECT count(*)::bigint AS total,
                count(*) FILTER (WHERE status = 'ACTIVE')::bigint AS active,
                count(*) FILTER (WHERE status = 'FROZEN')::bigint AS frozen,
                (SELECT count(DISTINCT wallet_id)::bigint FROM cashout_requests
                  WHERE state::text IN ('PENDING', 'PROCESSING')) AS pending
           FROM wallets",
    )
    .fetch_one(pool)
    .await
    .expect("wallet counts");
    use sqlx::Row as _;
    (
        row.get("total"),
        row.get("active"),
        row.get("frozen"),
        row.get("pending"),
    )
}
