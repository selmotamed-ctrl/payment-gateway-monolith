//! DB-gated tests for the global search route.
//!
//! Handlers are driven directly with a JSON payload. The database is the project test database
//! (override with `PG_TEST_DATABASE_URL`); the merchant and user rows are removed at the end.

use std::sync::Arc;

use ntex::http::Method;
use ntex::web::test;
use ntex::web::types::Payload;
use pg_domain_auth::{Channel, Principal, PrincipalKind};
use serde_json::{json, Value};
use uuid::Uuid;

use super::*;
use crate::config::CoreConfig;
use crate::state::AppState;

const MASTER_KEY: &str = "core-rs-search-slice-master-key-0123456789";
const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

fn database_url() -> String {
    std::env::var("PG_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_URL.to_owned())
}

async fn state_or_skip() -> Option<Arc<AppState>> {
    let url = database_url();
    match AppState::connect(CoreConfig::for_tests(&url, MASTER_KEY)).await {
        Ok(state) => Some(state),
        Err(error) => {
            eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
            None
        }
    }
}

fn principal(user_id: Uuid, role: &str, authorities: &[&str]) -> Principal {
    Principal {
        kind: PrincipalKind::Session,
        user_id: Some(user_id.to_string()),
        role: Some(role.to_owned()),
        merchant_id: None,
        application_id: None,
        authorities: authorities
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        scopes: Vec::new(),
        token_id: None,
        token_plane: None,
        session_jti: None,
        session_exp: None,
        session_channel: Some(Channel::Admin),
        app_scope_ids: Vec::new(),
    }
}

async fn insert_user(state: &AppState, email: &str, authorities: &[&str]) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, is_maker, is_checker,
                            mfa_required, status)
         VALUES ($1, now(), $2, 'COMPLIANCE'::\"UserRole\", $3::jsonb, true, true, false, 'ACTIVE')",
    )
    .bind(id)
    .bind(email)
    .bind(serde_json::json!(authorities))
    .execute(&state.pools.main)
    .await
    .expect("insert user");
    id
}

async fn insert_merchant(state: &AppState, display_name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO merchants (id, updated_at, version, legal_name, trade_name, display_name,
                                onboarding_channel, country, status, contact_email)
         VALUES ($1, now(), 1, $2, $2, $2, 'SELF_SERVICE', 'LY', 'ACTIVE', $3)",
    )
    .bind(id)
    .bind(display_name)
    .bind(format!("{id}@merchant-slice.local"))
    .execute(&state.pools.main)
    .await
    .expect("insert merchant");
    id
}

async fn cleanup(state: &AppState, merchant: Option<Uuid>, user: Uuid) {
    if let Some(merchant) = merchant {
        sqlx::query("DELETE FROM merchants WHERE id = $1")
            .bind(merchant)
            .execute(&state.pools.main)
            .await
            .expect("delete merchant");
    }
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user)
        .execute(&state.pools.main)
        .await
        .expect("delete user");
}

async fn call_search(
    state: &Arc<AppState>,
    principal: Option<&Principal>,
    body: &Value,
) -> (u16, Value) {
    let (request, payload, ()) = test::TestRequest::default()
        .method(Method::POST)
        .uri("/internal/admin/search")
        .header("content-type", "application/json")
        .payload(serde_json::to_vec(body).expect("json"))
        .to_http_parts();
    let response = search(state, &request, principal, Payload(payload)).await;
    let status = response.status().as_u16();
    let body = test::read_body(response).await;
    let value = serde_json::from_slice(&body[..]).unwrap_or(Value::Null);
    (status, value)
}

fn providers(body: &Value) -> Vec<&str> {
    body["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .filter_map(|group| group["type"].as_str())
        .collect()
}

#[tokio::test]
async fn merchant_and_user_hits_are_ranked_with_their_scores() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let unique = Uuid::new_v4().simple().to_string();
    let token = format!("Qq{unique}");
    let merchant = insert_merchant(&state, &token).await;
    let user = insert_user(
        &state,
        &format!("{}-ops@example.com", token.to_lowercase()),
        &["merchant:read"],
    )
    .await;
    let caller = principal(user, "COMPLIANCE", &["merchant:read", "user:read"]);

    let (status, body) = call_search(&state, Some(&caller), &json!({ "query": token })).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["partial"], false);
    assert_eq!(body["total"], 2);
    let groups = body["groups"].as_array().expect("groups");
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0]["type"], "merchant");
    assert_eq!(groups[0]["items"][0]["id"], merchant.to_string(), "{body}");
    assert_eq!(groups[0]["items"][0]["merchantId"], merchant.to_string());
    assert!(groups[0]["items"][0].get("score").is_none());
    assert_eq!(groups[1]["type"], "user");
    assert_eq!(groups[1]["items"][0]["id"], user.to_string(), "{body}");

    // Without `merchant:read` the merchant provider is silently skipped.
    let user_only = principal(user, "COMPLIANCE", &["security:read"]);
    let (status, body) = call_search(
        &state,
        Some(&user_only),
        &json!({ "query": token, "types": ["user", "merchant"] }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["partial"], false);
    assert_eq!(providers(&body), vec!["user"]);

    cleanup(&state, Some(merchant), user).await;
}

#[tokio::test]
async fn explicit_types_and_aliases_narrow_the_providers() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let unique = Uuid::new_v4().simple().to_string();
    let token = format!("Rr{unique}");
    let merchant = insert_merchant(&state, &format!("{token} Commerce")).await;
    let user = insert_user(
        &state,
        &format!("{}-ops@example.com", token.to_lowercase()),
        &[],
    )
    .await;
    let caller = principal(user, "COMPLIANCE", &["merchant:read", "user:read"]);

    let (status, body) = call_search(
        &state,
        Some(&caller),
        &json!({ "query": token, "types": ["merchant"] }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(providers(&body), vec!["merchant"]);

    let (status, body) = call_search(
        &state,
        Some(&caller),
        &json!({ "query": format!("type:user {token}") }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(providers(&body), vec!["user"], "type: alias");

    // An explicit empty list means "nothing", like the TS `new Set([])` path.
    let (status, body) = call_search(
        &state,
        Some(&caller),
        &json!({ "query": token, "types": [] }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 0);
    assert_eq!(body["partial"], false);

    cleanup(&state, Some(merchant), user).await;
}

#[tokio::test]
async fn an_unknown_term_returns_an_empty_non_partial_response() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let user = insert_user(&state, &format!("{}@search.local", Uuid::new_v4()), &[]).await;
    let caller = principal(user, "COMPLIANCE", &["merchant:read", "user:read"]);
    let (status, body) = call_search(
        &state,
        Some(&caller),
        &json!({ "query": format!("zz-no-match-{}", Uuid::new_v4()) }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["groups"].as_array().map(Vec::len), Some(0));
    assert_eq!(body["total"], 0);
    assert_eq!(body["partial"], false);
    assert_eq!(body["query"], body["query"].as_str().expect("query"));
    assert!(body["tookMs"].as_u64().is_some_and(|value| value >= 1));
    cleanup(&state, None, user).await;
}

#[tokio::test]
async fn validation_authority_and_staff_rules_are_enforced() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let user = insert_user(&state, &format!("{}@search.local", Uuid::new_v4()), &[]).await;
    let caller = principal(user, "COMPLIANCE", &["merchant:read"]);

    let (status, body) = call_search(&state, Some(&caller), &json!({ "query": "a" })).await;
    assert_eq!(status, 400);
    assert_eq!(body["code"], "INVALID_BODY");
    assert_eq!(body["details"][0]["path"][0], "query");

    let (status, body) = call_search(
        &state,
        Some(&caller),
        &json!({ "query": "acme", "types": ["voucher"] }),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["code"], "SEARCH_TYPE_UNSUPPORTED");
    assert_eq!(body["details"]["types"][0], "voucher");

    let (status, body) = call_search(
        &state,
        Some(&caller),
        &json!({ "query": "acme", "unexpected": true }),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["details"][0]["code"], "unrecognized_keys");

    // No staff-read authority at all.
    let no_read = principal(user, "COMPLIANCE", &[]);
    let (status, body) = call_search(&state, Some(&no_read), &json!({ "query": "acme" })).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "AUTHORITY_REQUIRED");
    assert_eq!(body["details"]["required"][0], "merchant:read");

    // A merchant principal never reaches the admin channel.
    let mut merchant_user = principal(user, "MERCHANT_ADMIN", &["merchant:read"]);
    merchant_user.merchant_id = Some(Uuid::new_v4().to_string());
    let (status, body) =
        call_search(&state, Some(&merchant_user), &json!({ "query": "acme" })).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "STAFF_PRINCIPAL_REQUIRED");

    let (status, body) = call_search(&state, None, &json!({ "query": "acme" })).await;
    assert_eq!(status, 401);
    assert_eq!(body["code"], "AUTH_REQUIRED");

    cleanup(&state, None, user).await;
}

#[tokio::test]
async fn the_approval_provider_returns_a_real_row_and_status_filter() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let user = insert_user(&state, &format!("{}@search.local", Uuid::new_v4()), &[]).await;
    let approval = Uuid::new_v4();
    let subject = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO approval_requests
             (id, updated_at, subject_type, subject_id, payload_diff_json, maker_user_id, state)
         VALUES ($1, now(), 'TEST_SUBJECT', $2, '{}'::jsonb, $3, 'PENDING_REVIEW')",
    )
    .bind(approval)
    .bind(&subject)
    .bind(user)
    .execute(&state.pools.main)
    .await
    .expect("insert approval");
    let caller = principal(user, "COMPLIANCE", &["approval:read"]);

    let (status, body) = call_search(
        &state,
        Some(&caller),
        &json!({ "query": subject.clone(), "types": ["approval"] }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["partial"], false);
    assert_eq!(providers(&body), vec!["approval"]);
    assert_eq!(body["groups"][0]["items"][0]["id"], approval.to_string());
    assert_eq!(body["groups"][0]["items"][0]["status"], "PENDING_REVIEW");

    // `status:` filters on the provider's own enum, and an unmatched status yields no group.
    let (status, body) = call_search(
        &state,
        Some(&caller),
        &json!({ "query": format!("status:APPROVED {subject}"), "types": ["approval"] }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 0);

    sqlx::query("DELETE FROM approval_requests WHERE id = $1")
        .bind(approval)
        .execute(&state.pools.main)
        .await
        .expect("delete approval");
    cleanup(&state, None, user).await;
}

/// The adjustment provider projected the `AdjustmentType` enum without a `::text` cast, so sqlx
/// failed to decode every row and the whole provider reported `partial` on every search. The
/// provider must return the seeded adjustment instead.
#[tokio::test]
async fn the_adjustment_provider_decodes_its_type_enum() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some((adjustment, term)): Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, COALESCE(NULLIF(reason, ''), external_dispute_ref, id::text) \
           FROM adjustments ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .fetch_optional(&state.pools.main)
    .await
    .expect("load adjustment") else {
        eprintln!("SKIP: the search database has no adjustments");
        return;
    };
    let term: String = term.chars().take(12).collect();
    let parsed = pg_search::parse_query_with_limit(&term, 5).expect("term is valid");
    let authorities = vec!["finance:read".to_owned()];
    let actor = super::Actor {
        role: "FINANCE",
        authorities: &authorities,
    };
    let candidates = super::providers::run(
        &state.pools.main,
        SearchType::Adjustment,
        &parsed,
        actor,
        15,
    )
    .await
    .expect("adjustment provider must not fail decoding");
    assert!(
        candidates
            .iter()
            .any(|row| row.hit.id == adjustment.to_string()),
        "the seeded adjustment is missing from its own search: {term:?}"
    );

    // The whole route must report the group and stay non-partial for the same term.
    let caller = principal(Uuid::new_v4(), "FINANCE", &["finance:read"]);
    let (status, body) = call_search(
        &state,
        Some(&caller),
        &json!({ "query": term, "types": ["adjustment"] }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["partial"], false, "{body}");
    assert_eq!(providers(&body), vec!["adjustment"], "{body}");
}

/// The 1-2 character early-stop path must return exactly the newest `take` matches of the full
/// predicate (attempt columns plus merchant names), in the same order. The reference query below
/// is the unbounded OR; on a seeded dataset it is what the former generic branch produced.
#[tokio::test]
async fn short_terms_return_the_same_newest_attempts_as_the_unbounded_or() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some(reference): Option<String> = sqlx::query_scalar(
        "SELECT reference FROM payment_attempts ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .fetch_optional(&state.pools.main)
    .await
    .expect("load reference") else {
        eprintln!("SKIP: the search database has no payment_attempts");
        return;
    };
    let term: String = reference.chars().take(2).collect();
    assert_eq!(
        term.chars().count(),
        2,
        "seeded reference is too short: {reference}"
    );

    let parsed = pg_search::parse_query_with_limit(&term, 5).expect("term is valid");
    let authorities = vec!["attempt:read".to_owned(), "merchant:read".to_owned()];
    let actor = super::Actor {
        role: "COMPLIANCE",
        authorities: &authorities,
    };
    let take = 15_i64;
    let candidates = super::providers::run(
        &state.pools.main,
        SearchType::PaymentAttempt,
        &parsed,
        actor,
        take,
    )
    .await
    .expect("attempt provider");
    let actual: Vec<String> = candidates.iter().map(|row| row.hit.id.clone()).collect();

    let expected: Vec<Uuid> = sqlx::query_scalar(
        "SELECT a.id FROM payment_attempts a \
          WHERE (a.reference ILIKE '%' || $1 || '%' \
              OR a.provider_reference ILIKE '%' || $1 || '%' \
              OR a.network_reference ILIKE '%' || $1 || '%' \
              OR a.gateway_reference ILIKE '%' || $1 || '%' \
              OR a.idempotency_key = $1 \
              OR a.merchant_id IN (SELECT m2.id FROM merchants m2 \
                    WHERE m2.trade_name ILIKE '%' || $1 || '%' \
                       OR m2.legal_name ILIKE '%' || $1 || '%')) \
          ORDER BY a.created_at DESC, a.id DESC LIMIT $2",
    )
    .bind(&term)
    .bind(take)
    .fetch_all(&state.pools.main)
    .await
    .expect("reference query");
    let expected: Vec<String> = expected.into_iter().map(|id| id.to_string()).collect();

    assert_eq!(
        actual, expected,
        "term {term:?} returned a different newest set"
    );
    assert!(
        actual.len() <= usize::try_from(take).expect("take"),
        "limit respected"
    );
}

#[tokio::test]
async fn full_idempotency_key_matches_but_partial_does_not() {
    let Some(state) = state_or_skip().await else {
        return;
    };
    let Some((attempt_id, full_key)): Option<(Uuid, String)> = sqlx::query_as(
        "SELECT a.id, a.idempotency_key FROM payment_attempts a \
          WHERE length(a.idempotency_key) >= 10 \
            AND a.idempotency_key NOT ILIKE '%' || a.reference || '%' \
          ORDER BY a.created_at DESC, a.id DESC LIMIT 1",
    )
    .fetch_optional(&state.pools.main)
    .await
    .expect("load idempotency key") else {
        eprintln!("SKIP: the search database has no suitable idempotency_key");
        return;
    };

    let authorities = vec!["attempt:read".to_owned(), "merchant:read".to_owned()];
    let actor = super::Actor {
        role: "COMPLIANCE",
        authorities: &authorities,
    };

    let parsed_full = pg_search::parse_query_with_limit(&full_key, 10).expect("full key");
    let found = super::providers::run(
        &state.pools.main,
        SearchType::PaymentAttempt,
        &parsed_full,
        actor,
        10,
    )
    .await
    .expect("full search");
    assert!(
        found.iter().any(|row| row.hit.id == attempt_id.to_string()),
        "exact idempotency_key {full_key:?} must find attempt {attempt_id}"
    );

    let partial = &full_key[..full_key.len() / 2];
    let parsed_partial = pg_search::parse_query_with_limit(partial, 10).expect("partial key");
    let not_found = super::providers::run(
        &state.pools.main,
        SearchType::PaymentAttempt,
        &parsed_partial,
        actor,
        10,
    )
    .await
    .expect("partial search");
    assert!(
        !not_found
            .iter()
            .any(|row| row.hit.id == attempt_id.to_string()),
        "partial idempotency_key {partial:?} must not match attempt {attempt_id}"
    );
}
