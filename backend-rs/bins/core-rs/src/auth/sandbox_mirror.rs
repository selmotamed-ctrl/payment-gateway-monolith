//! Live → Sandbox session user mirror (P8-T05).
//!
//! Port of `ensureSandboxMirrorUser` / `shouldRefreshSandboxMirror`
//! (`core-back/api/middleware/authDoubleCheck.ts:181-313` at `520e07bc`).
//!
//! The Sandbox plane is a separate database, so a staff or merchant session minted by the Live
//! core names a user that does not exist there. Only the **Sandbox** core calls this, and only
//! after the token's signature, audience, expiry and revocation have been verified, so every value
//! written comes from the signed claims, never from a header or the request body:
//!
//! - the first Sandbox request creates the user row (and, for a merchant session, an `ACTIVE`
//!   merchant envelope) from the claims;
//! - a later request refreshes the row only when the token was issued after the row was last
//!   written, the row is still `ACTIVE` and the role, merchant, authorities or app scopes differ.
//!   An older token therefore never downgrades a mirror that a newer login already refreshed, and
//!   a Sandbox row that was suspended locally stays suspended.
//!
//! Concurrent first requests (a page fires several calls at once) race on the insert; the insert
//! is `ON CONFLICT DO NOTHING` and the row is re-read, so every racer sees the same row.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use pg_db::{DbError, UserRow};
use pg_domain_auth::{parse_authorities, SessionClaims};
use sqlx::Row as _;
use uuid::Uuid;

use super::string_array;

/// Roles that may act as a checker in the mirror (`MIRROR_CHECKER_ROLES`).
const MIRROR_CHECKER_ROLES: [&str; 4] = ["SECURITY_ADMIN", "FINANCE", "MLRO", "COMPLIANCE"];

/// The `"UserRole"` enum. A claim outside it is never written (it would be a cast error).
const USER_ROLES: [&str; 10] = [
    "GATEWAY_ADMIN",
    "SECURITY_ADMIN",
    "FINANCE",
    "OPERATOR",
    "COMPLIANCE",
    "MLRO",
    "SUPPORT",
    "MERCHANT_ADMIN",
    "MERCHANT_STAFF",
    "MERCHANT_CASHIER",
];

/// The mirrored identity, taken from verified claims only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MirrorClaims {
    pub user_id: Uuid,
    pub role: String,
    pub merchant_id: Option<Uuid>,
    pub authorities: Vec<String>,
    pub app_scope_ids: Vec<String>,
    /// True when the signed session already completed MFA.
    pub mfa_completed: bool,
    /// Authoritative `users.mfa_required` snapshot carried by the token (`mfar`). Legacy tokens
    /// without the claim fall back to `!mfa_completed` (fail closed).
    pub mfa_required: Option<bool>,
    /// `users.is_maker` / `users.is_checker` snapshots carried by the token.
    pub is_maker: Option<bool>,
    pub is_checker: Option<bool>,
    /// `iat` in milliseconds; `None` never refreshes an existing row.
    pub issued_at_ms: Option<i128>,
}

impl MirrorClaims {
    /// Claims that can be mirrored, or `None` (unknown role, malformed ids, no authorities). A
    /// `None` leaves the request to the normal `SESSION_USER_MISSING` answer.
    pub(crate) fn from_session(claims: &SessionClaims) -> Option<Self> {
        let user_id = claims.sub.parse::<Uuid>().ok()?;
        if !USER_ROLES.contains(&claims.role.as_str()) || claims.authorities.is_empty() {
            return None;
        }
        let merchant_id = match claims.merchant_id.as_deref() {
            None | Some("") => None,
            Some(value) => Some(value.parse::<Uuid>().ok()?),
        };
        Some(Self {
            user_id,
            role: claims.role.clone(),
            merchant_id,
            authorities: claims.authorities.clone(),
            app_scope_ids: claims.app_scope_ids.clone(),
            mfa_completed: claims.mfa,
            mfa_required: claims.mfa_required,
            is_maker: claims.maker,
            is_checker: claims.checker,
            issued_at_ms: claims.issued_at_millis(),
        })
    }

    fn is_checker(&self) -> bool {
        self.is_checker
            .unwrap_or_else(|| MIRROR_CHECKER_ROLES.contains(&self.role.as_str()))
    }

    fn is_maker(&self) -> bool {
        self.is_maker.unwrap_or(false)
    }

    fn mfa_required(&self) -> bool {
        self.mfa_required.unwrap_or(!self.mfa_completed)
    }
}

/// The authoritative Live auth context returned by `/internal/auth/introspect` (or the shared
/// plane-neutral snapshot) and mirrored into the Sandbox database verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuthoritativeMirror {
    pub user_id: Uuid,
    pub status: String,
    pub role: String,
    pub merchant_id: Option<Uuid>,
    pub authorities: Vec<String>,
    pub app_scope_ids: Vec<String>,
    pub mfa_required: bool,
    pub is_maker: bool,
    pub is_checker: bool,
    pub merchant_status: Option<String>,
    pub merchant_trade_name: Option<String>,
}

/// Upsert the mirror row from authoritative Live state, preserving no stale local synthesis:
/// role, authorities, app scopes, MFA requirement, maker/checker flags and the merchant envelope
/// status all come from the authoritative context. A local mirror row suspended by a prior local
/// action stays suspended (the caller then rejects the session), so an upsert never unsuspends a
/// local row. Returns `None` when the authoritative status is not ACTIVE.
pub(crate) async fn sync_authoritative(
    pool: &sqlx::PgPool,
    mirror: &AuthoritativeMirror,
    now: DateTime<Utc>,
) -> Result<Option<UserRow>, DbError> {
    if mirror.status != "ACTIVE" {
        return Ok(None);
    }
    let mut tx = pool.begin().await?;
    if let Some(merchant_id) = mirror.merchant_id {
        let status = mirror.merchant_status.as_deref().unwrap_or("ACTIVE");
        // The caller rejects non-ACTIVE merchant sessions; store the authoritative status when
        // active and preserve an inactive status fail-closed otherwise.
        let status = if status == "ACTIVE" { "ACTIVE" } else { status };
        let short = &merchant_id.simple().to_string()[..8];
        let fallback = format!("Sandbox Merchant {short}");
        let name = mirror
            .merchant_trade_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(&fallback);
        sqlx::query(
            "INSERT INTO merchants (id, updated_at, legal_name, trade_name, onboarding_channel,
                                    country, status, kyb_status, contact_email)
             VALUES ($1, $2, $3, $3, 'SANDBOX', 'LY',
                     $4::\"MerchantStatus\", 'VERIFIED'::\"KybStatus\", $5)
             ON CONFLICT (id) DO UPDATE
                SET status = EXCLUDED.status, updated_at = EXCLUDED.updated_at,
                    trade_name = CASE WHEN merchants.trade_name = $6 THEN EXCLUDED.trade_name
                                      ELSE merchants.trade_name END,
                    legal_name = CASE WHEN merchants.legal_name = $6 THEN EXCLUDED.legal_name
                                      ELSE merchants.legal_name END",
        )
        .bind(merchant_id)
        .bind(now.naive_utc())
        .bind(name)
        .bind(status)
        .bind(format!("sandbox+{merchant_id}@sandbox.local"))
        .bind(&fallback)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, merchant_id, authorities_map,
                            app_scope_ids, is_maker, is_checker, mfa_required, status)
         VALUES ($1, $2, $3, $4::\"UserRole\", $5, $6, $7, $8, $9, $10, 'ACTIVE'::\"UserStatus\")
         ON CONFLICT (id) DO UPDATE
            SET updated_at = EXCLUDED.updated_at,
                role = EXCLUDED.role,
                merchant_id = EXCLUDED.merchant_id,
                authorities_map = EXCLUDED.authorities_map,
                app_scope_ids = EXCLUDED.app_scope_ids,
                is_maker = EXCLUDED.is_maker,
                is_checker = EXCLUDED.is_checker,
                mfa_required = EXCLUDED.mfa_required
          WHERE users.status = 'ACTIVE'::\"UserStatus\"",
    )
    .bind(mirror.user_id)
    .bind(now.naive_utc())
    .bind(format!("sandbox+{}@sandbox.local", mirror.user_id))
    .bind(&mirror.role)
    .bind(mirror.merchant_id)
    .bind(serde_json::json!(mirror.authorities))
    .bind(serde_json::json!(mirror.app_scope_ids))
    .bind(mirror.is_maker)
    .bind(mirror.is_checker)
    .bind(mirror.mfa_required)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    crate::security::mfa::invalidate_mfa_required(mirror.user_id);
    pg_db::find_user(pool, mirror.user_id).await
}

/// `shouldRefreshSandboxMirror`: refresh only from a newer token, only an `ACTIVE` row, and only
/// when something changed.
pub(crate) fn should_refresh(
    existing: &UserRow,
    updated_at: DateTime<Utc>,
    claims: &MirrorClaims,
) -> bool {
    let issued_at = claims.issued_at_ms.unwrap_or(0);
    if issued_at <= i128::from(updated_at.timestamp_millis()) {
        return false;
    }
    if !existing.is_active() {
        return false;
    }
    let authorities = parse_authorities(&existing.authorities_map);
    let scopes = string_array(&existing.app_scope_ids);
    existing.role != claims.role
        || existing.merchant_id != claims.merchant_id
        || authorities != claims.authorities
        || scopes != claims.app_scope_ids
        || existing.mfa_required != claims.mfa_required()
        || existing.is_maker != claims.is_maker()
        || existing.is_checker != claims.is_checker()
}

/// Find the Sandbox user for `claims`, creating or refreshing the mirror row.
///
/// # Errors
/// A database failure.
pub(crate) async fn ensure_user(
    pool: &sqlx::PgPool,
    claims: &MirrorClaims,
) -> Result<Option<UserRow>, DbError> {
    if let Some(existing) = pg_db::find_user(pool, claims.user_id).await? {
        let updated_at = user_updated_at(pool, claims.user_id).await?;
        if !should_refresh(&existing, updated_at, claims) {
            return Ok(Some(existing));
        }
        refresh(pool, claims).await?;
        crate::security::mfa::invalidate_mfa_required(claims.user_id);
        tracing::info!(
            user_id = %claims.user_id,
            role = %claims.role,
            "sandbox session mirror refreshed from a newer token"
        );
        return pg_db::find_user(pool, claims.user_id).await;
    }
    create(pool, claims).await?;
    crate::security::mfa::invalidate_mfa_required(claims.user_id);
    tracing::info!(
        user_id = %claims.user_id,
        role = %claims.role,
        merchant = claims.merchant_id.is_some(),
        "sandbox session mirror created"
    );
    pg_db::find_user(pool, claims.user_id).await
}

async fn user_updated_at(pool: &sqlx::PgPool, id: Uuid) -> Result<DateTime<Utc>, DbError> {
    // `users.updated_at` is `TIMESTAMP(3)` without a zone and is written in UTC.
    let row =
        sqlx::query("SELECT updated_at AT TIME ZONE 'UTC' AS updated_at FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await?;
    Ok(row.get("updated_at"))
}

async fn refresh(pool: &sqlx::PgPool, claims: &MirrorClaims) -> Result<(), DbError> {
    let mut tx = pool.begin().await?;
    if let Some(merchant_id) = claims.merchant_id {
        insert_merchant_envelope(&mut tx, merchant_id).await?;
    }
    sqlx::query(
        "UPDATE users
            SET role = $2::\"UserRole\", merchant_id = $3, authorities_map = $4,
                app_scope_ids = $5, is_maker = $6, is_checker = $7, mfa_required = $8,
                updated_at = now() AT TIME ZONE 'UTC'
          WHERE id = $1 AND status = 'ACTIVE'",
    )
    .bind(claims.user_id)
    .bind(&claims.role)
    .bind(claims.merchant_id)
    .bind(serde_json::json!(claims.authorities))
    .bind(serde_json::json!(claims.app_scope_ids))
    .bind(claims.is_maker())
    .bind(claims.is_checker())
    .bind(claims.mfa_required())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn create(pool: &sqlx::PgPool, claims: &MirrorClaims) -> Result<(), DbError> {
    let mut tx = pool.begin().await?;
    if let Some(merchant_id) = claims.merchant_id {
        insert_merchant_envelope(&mut tx, merchant_id).await?;
    }
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, merchant_id, authorities_map,
                            app_scope_ids, is_maker, is_checker, mfa_required, status)
         VALUES ($1, now() AT TIME ZONE 'UTC', $2, $3::\"UserRole\", $4, $5, $6, $7, $8,
                 $9, 'ACTIVE'::\"UserStatus\")
         ON CONFLICT DO NOTHING",
    )
    .bind(claims.user_id)
    .bind(format!("sandbox+{}@sandbox.local", claims.user_id))
    .bind(&claims.role)
    .bind(claims.merchant_id)
    .bind(serde_json::json!(claims.authorities))
    .bind(serde_json::json!(claims.app_scope_ids))
    .bind(claims.is_maker())
    .bind(claims.is_checker())
    .bind(claims.mfa_required())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn insert_merchant_envelope(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    merchant_id: Uuid,
) -> Result<(), DbError> {
    let short = &merchant_id.simple().to_string()[..8];
    let name = format!("Sandbox Merchant {short}");
    sqlx::query(
        "INSERT INTO merchants (id, updated_at, legal_name, trade_name, onboarding_channel,
                                country, status, kyb_status, contact_email)
         VALUES ($1, now() AT TIME ZONE 'UTC', $2, $2, 'SANDBOX', 'LY',
                 'ACTIVE'::\"MerchantStatus\", 'VERIFIED'::\"KybStatus\", $3)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(merchant_id)
    .bind(name)
    .bind(format!("sandbox+{merchant_id}@sandbox.local"))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;
    use serde_json::json;

    fn claims(authorities: &[&str], issued_at_ms: Option<i128>) -> MirrorClaims {
        MirrorClaims {
            user_id: Uuid::nil(),
            role: "COMPLIANCE".to_owned(),
            merchant_id: None,
            authorities: authorities
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            app_scope_ids: Vec::new(),
            mfa_completed: true,
            mfa_required: Some(false),
            is_maker: Some(false),
            is_checker: Some(true),
            issued_at_ms,
        }
    }

    fn row(status: &str, authorities: &[&str]) -> UserRow {
        UserRow {
            id: Uuid::nil(),
            status: status.to_owned(),
            role: "COMPLIANCE".to_owned(),
            merchant_id: None,
            authorities_map: json!(authorities),
            app_scope_ids: json!([]),
            sessions_invalid_before: None,
            mfa_required: false,
            last_activity_at: None,
            is_maker: false,
            is_checker: true,
        }
    }

    fn at(ms: i64) -> DateTime<Utc> {
        Utc.timestamp_millis_opt(ms).single().expect("valid")
    }

    #[test]
    fn only_a_newer_token_with_changed_authorities_refreshes_an_active_row() {
        let existing = row("ACTIVE", &["a"]);
        // Same authorities: nothing to do.
        assert!(!should_refresh(
            &existing,
            at(1_000),
            &claims(&["a"], Some(2_000))
        ));
        // Changed and newer: refresh.
        assert!(should_refresh(
            &existing,
            at(1_000),
            &claims(&["a", "b"], Some(2_000))
        ));
        // Changed but older (or equal): a stale token never downgrades a newer mirror.
        assert!(!should_refresh(
            &existing,
            at(3_000),
            &claims(&["a", "b"], Some(2_000))
        ));
        assert!(!should_refresh(
            &existing,
            at(2_000),
            &claims(&["a", "b"], Some(2_000))
        ));
        // No `iat`: never refresh.
        assert!(!should_refresh(
            &existing,
            at(1_000),
            &claims(&["a", "b"], None)
        ));
        // A locally suspended row stays as it is.
        let suspended = row("SUSPENDED", &["a"]);
        assert!(!should_refresh(
            &suspended,
            at(1_000),
            &claims(&["a", "b"], Some(2_000))
        ));
    }

    #[test]
    fn only_well_formed_claims_with_authorities_are_mirrored() {
        let user = Uuid::new_v4();
        let mut session =
            SessionClaims::new(user.to_string(), "COMPLIANCE").with_authorities(["admin:read"]);
        session.iat = Some(10);
        let mirrored = MirrorClaims::from_session(&session).expect("mirrorable");
        assert_eq!(mirrored.user_id, user);
        assert_eq!(mirrored.issued_at_ms, Some(10_000));
        assert!(mirrored.is_checker());

        let empty = SessionClaims::new(user.to_string(), "COMPLIANCE");
        assert!(MirrorClaims::from_session(&empty).is_none());

        let unknown_role =
            SessionClaims::new(user.to_string(), "ROOT").with_authorities(["admin:read"]);
        assert!(MirrorClaims::from_session(&unknown_role).is_none());

        let bad_subject = SessionClaims::new("not-a-uuid", "COMPLIANCE").with_authorities(["x"]);
        assert!(MirrorClaims::from_session(&bad_subject).is_none());

        let mut bad_merchant =
            SessionClaims::new(user.to_string(), "MERCHANT_ADMIN").with_authorities(["x"]);
        bad_merchant.merchant_id = Some("nope".to_owned());
        assert!(MirrorClaims::from_session(&bad_merchant).is_none());
    }

    // ---- database-backed: the real `AuthService` session path on the Sandbox plane ----

    const MASTER_KEY: &str = "core-rs-sandbox-mirror-test-key-0123456789";
    const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

    async fn pool_or_skip() -> Option<sqlx::PgPool> {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| DEFAULT_URL.to_owned());
        match sqlx::postgres::PgPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
        {
            Ok(pool) => Some(pool),
            Err(error) => {
                if std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1") {
                    panic!("REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}: {error}");
                }
                eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
                None
            }
        }
    }

    fn service(
        pool: &sqlx::PgPool,
        plane: pg_domain_auth::ExecutionPlane,
    ) -> super::super::AuthService {
        let mut service = super::super::AuthService::with_auth_state(
            pool.clone(),
            MASTER_KEY.to_owned(),
            plane,
            std::sync::Arc::new(pg_redis::auth_state::MemoryAuthStateStore::default()),
        );
        // These mirror tests exercise the local-development claims fallback explicitly; deployed
        // Test/Production configurations keep it disabled (see `claims_fallback_requires_...`).
        if plane == pg_domain_auth::ExecutionPlane::Sandbox {
            service.claims_fallback_allowed = true;
        }
        service
    }

    fn headers(
        user: Uuid,
        role: &str,
        merchant: Option<Uuid>,
        authorities: &[&str],
        issued: DateTime<Utc>,
    ) -> ntex::http::HeaderMap {
        let channel = if merchant.is_some() {
            pg_domain_auth::Channel::Merchant
        } else {
            pg_domain_auth::Channel::Admin
        };
        let mut claims = SessionClaims::new(user.to_string(), role)
            .with_authorities(authorities.iter().copied())
            .with_channel(channel)
            .expect("channel");
        claims.merchant_id = merchant.map(|id| id.to_string());
        claims.jti = Some(Uuid::new_v4().to_string());
        claims.iat = Some(issued.timestamp());
        claims.exp = Some(issued.timestamp() + pg_domain_auth::SESSION_TTL_SECONDS);
        let token = pg_domain_auth::sign_session_at(&claims, MASTER_KEY, issued).expect("sign");
        let mut map = ntex::http::HeaderMap::new();
        map.insert(
            ntex::http::header::AUTHORIZATION,
            ntex::http::header::HeaderValue::from_str(&format!("Bearer {token}")).expect("header"),
        );
        map
    }

    async fn cleanup(pool: &sqlx::PgPool, user: Uuid, merchant: Option<Uuid>) {
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user)
            .execute(pool)
            .await;
        if let Some(merchant) = merchant {
            let _ = sqlx::query("DELETE FROM merchants WHERE id = $1")
                .bind(merchant)
                .execute(pool)
                .await;
        }
    }

    #[tokio::test]
    async fn a_live_session_is_mirrored_on_first_sandbox_use_and_refreshed_by_a_newer_login() {
        let Some(pool) = pool_or_skip().await else {
            return;
        };
        let user = Uuid::new_v4();
        let sandbox = service(&pool, pg_domain_auth::ExecutionPlane::Sandbox);
        let live = service(&pool, pg_domain_auth::ExecutionPlane::Live);
        let first_login = Utc::now() - chrono::Duration::minutes(5);
        let first = headers(user, "COMPLIANCE", None, &["admin:read"], first_login);

        // The Live plane never writes a user row.
        let error = live
            .authenticate(&first, Utc::now())
            .await
            .expect_err("live refuses");
        assert_eq!(error.code, "SESSION_USER_MISSING");

        // A page fires several calls at once: every racer resolves the same mirrored row.
        let calls = (0..4).map(|_| sandbox.authenticate(&first, Utc::now()));
        for result in futures_util::future::join_all(calls).await {
            let principal = result.expect("mirrored principal");
            assert_eq!(
                principal.user_id.as_deref(),
                Some(user.to_string().as_str())
            );
            assert_eq!(principal.authorities, vec!["admin:read".to_owned()]);
        }
        let mirrored = pg_db::find_user(&pool, user)
            .await
            .expect("read")
            .expect("row");
        assert!(mirrored.is_active());
        assert!(
            mirrored.mfa_required,
            "a token without the MFA claim must keep the mirror MFA-gated (fail closed)"
        );

        // A newer login with changed authorities refreshes the mirror …
        let second = headers(
            user,
            "COMPLIANCE",
            None,
            &["admin:read", "admin:write"],
            // `iat` has one-second precision: a re-login is strictly after the mirror write.
            Utc::now() + chrono::Duration::seconds(2),
        );
        let principal = sandbox
            .authenticate(&second, Utc::now() + chrono::Duration::seconds(2))
            .await
            .expect("refreshed");
        assert_eq!(principal.authorities.len(), 2);
        // … and the older token can no longer downgrade it.
        let principal = sandbox
            .authenticate(&first, Utc::now())
            .await
            .expect("older token");
        assert_eq!(principal.authorities.len(), 2);

        // A locally suspended mirror stays suspended.
        sqlx::query("UPDATE users SET status = 'SUSPENDED' WHERE id = $1")
            .bind(user)
            .execute(&pool)
            .await
            .expect("suspend");
        let third = headers(
            user,
            "COMPLIANCE",
            None,
            &["admin:read"],
            Utc::now() + chrono::Duration::seconds(5),
        );
        let error = sandbox
            .authenticate(&third, Utc::now() + chrono::Duration::seconds(5))
            .await
            .expect_err("inactive");
        assert_eq!(error.code, "SESSION_USER_INACTIVE");

        cleanup(&pool, user, None).await;
    }

    #[tokio::test]
    async fn a_merchant_session_gets_an_active_sandbox_merchant_envelope() {
        let Some(pool) = pool_or_skip().await else {
            return;
        };
        let user = Uuid::new_v4();
        let merchant = Uuid::new_v4();
        let sandbox = service(&pool, pg_domain_auth::ExecutionPlane::Sandbox);
        let map = headers(
            user,
            "MERCHANT_ADMIN",
            Some(merchant),
            &["merchant:read"],
            Utc::now(),
        );
        let principal = sandbox
            .authenticate(&map, Utc::now())
            .await
            .expect("mirrored");
        assert_eq!(
            principal.merchant_id.as_deref(),
            Some(merchant.to_string().as_str())
        );
        let status: String = sqlx::query_scalar("SELECT status::text FROM merchants WHERE id = $1")
            .bind(merchant)
            .fetch_one(&pool)
            .await
            .expect("merchant envelope");
        assert_eq!(status, "ACTIVE");
        cleanup(&pool, user, Some(merchant)).await;
    }

    #[tokio::test]
    async fn sandbox_portfolio_mirrors_trade_name_and_repairs_only_placeholders() {
        let Some(pool) = pool_or_skip().await else {
            return;
        };
        let merchant = Uuid::new_v4();
        let mirror = AuthoritativeMirror {
            user_id: Uuid::new_v4(),
            role: "MERCHANT_ADMIN".into(),
            status: "ACTIVE".into(),
            merchant_id: Some(merchant),
            merchant_status: Some("ACTIVE".into()),
            merchant_trade_name: Some("متجر الاختبار".into()),
            authorities: vec!["merchant:read".into()],
            app_scope_ids: vec![],
            is_maker: true,
            is_checker: false,
            mfa_required: true,
        };
        let fallback = format!("Sandbox Merchant {}", &merchant.to_string()[..8]);
        for (previous, expected) in [
            (None, "متجر الاختبار"),
            (Some(fallback.as_str()), "متجر الاختبار"),
            (Some("Custom"), "Custom"),
        ] {
            if let Some(name) = previous {
                sqlx::query("UPDATE merchants SET trade_name = $2, legal_name = $2 WHERE id = $1")
                    .bind(merchant)
                    .bind(name)
                    .execute(&pool)
                    .await
                    .expect("set prior name");
            }
            sync_authoritative(&pool, &mirror, Utc::now())
                .await
                .expect("sync")
                .expect("user");
            let names: (String, String) =
                sqlx::query_as("SELECT trade_name, legal_name FROM merchants WHERE id = $1")
                    .bind(merchant)
                    .fetch_one(&pool)
                    .await
                    .expect("shop");
            assert_eq!(names, (expected.to_owned(), expected.to_owned()));
        }
        cleanup(&pool, mirror.user_id, Some(merchant)).await;
    }
}
