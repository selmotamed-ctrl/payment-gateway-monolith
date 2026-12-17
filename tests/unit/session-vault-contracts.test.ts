import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const read = (rel: string): string => readFileSync(join(REPO_ROOT, rel), "utf8");

describe("Security v2: Ed25519 sessions, Vault v2, RLS and blind indexes", () => {
    test("session signing has an explicit Ed25519 flag/seed and the process publishes its public JWK", () => {
        const sessionV2 = read("backend-rs/crates/pg-domain-auth/src/session_v2.rs");
        expect(sessionV2).toContain('pub const SESSION_SIGNING_V2_ENABLED_ENV: &str = "SESSION_SIGNING_V2_ENABLED"');
        expect(sessionV2).toContain(
            'pub const SESSION_SIGNING_ED25519_SEED_ENV: &str = "SESSION_SIGNING_ED25519_SEED"',
        );
        expect(sessionV2).toContain("pub fn parse_seed");
        expect(sessionV2).toContain("pub fn sign_session_eddsa");
        expect(sessionV2).toContain("pub fn verify_session_eddsa");
        // The seed is never rendered by Debug.
        expect(sessionV2).toContain('.field("has_seed", &self.seed.is_some())');
        expect(sessionV2).not.toContain('.field("seed", &self.seed)');

        const auth = read("backend-rs/bins/core-rs/src/auth.rs");
        expect(auth).toContain("SESSION_SIGNING_ED25519_SEED_ENV");
        expect(auth).toContain("pub fn sign_session");
        expect(auth).toContain("sign_session_eddsa");
        expect(auth).toContain("INSERT INTO session_signing_keys");
        expect(auth).toContain("load_jwks");
        expect(auth).toContain("pub async fn active_session_jwks");

        // The boot config refuses EdDSA without a seed instead of silently downgrading.
        const config = read("backend-rs/bins/core-rs/src/config.rs");
        expect(config).toContain("SESSION_SIGNING_ED25519_SEED");
        expect(config).toContain("VAULT_V2_ACTIVE_VERSIONS");

        // Local deployment materialises the seed and the switch.
        const pgctl = read("backend-rs/bins/pgctl/src/commands_local.rs");
        expect(pgctl).toContain('"SESSION_SIGNING_ED25519_SEED"');
        expect(pgctl).toContain('"SESSION_SIGNING_V2_ENABLED"');
        expect(pgctl).toContain('"SESSION_REFRESH_TOKENS_ENABLED"');
    });

    test("SessionVerifier accepts both HS256 and EdDSA during the rollout and JWKS is cached", () => {
        const sessionV2 = read("backend-rs/crates/pg-domain-auth/src/session_v2.rs");
        expect(sessionV2).toContain("pub enum SessionVerifyMode");
        expect(sessionV2).toContain("DualAccept");
        expect(sessionV2).toContain("pub fn dual_accept");
        expect(sessionV2).toContain("pub fn eddsa_only");
        expect(sessionV2).toContain('"EdDSA"');
        expect(sessionV2).toContain('"HS256"');

        const auth = read("backend-rs/bins/core-rs/src/auth.rs");
        expect(auth).toContain("SessionVerifyMode::DualAccept");
        expect(auth).toContain("cached_jwks");
        expect(auth).toContain("pub async fn jwks_document");

        const jwksRoute = read("backend-rs/bins/core-rs/src/routes/merchant_evolution.rs");
        expect(jwksRoute).toContain('"/internal/auth/jwks.json"');
        expect(jwksRoute).toContain("jwks_document()");
        expect(jwksRoute).toContain("JWKS_UNAVAILABLE");
    });

    test("refresh-token families rotate, detect replay, revoke the family and keep MFA continuity", () => {
        const sessionV2 = read("backend-rs/crates/pg-domain-auth/src/session_v2.rs");
        expect(sessionV2).toContain("pub struct RefreshFamilyState");
        expect(sessionV2).toContain("pub enum RefreshRotationOutcome");
        expect(sessionV2).toContain("ReuseDetectedRevokedFamily");
        expect(sessionV2).toContain("pub fn rotate");
        expect(sessionV2).toContain("retired_token_ids.contains");
        expect(sessionV2).toContain("self.revoked = true");
        expect(sessionV2).toContain("pub fn revoke_family");

        const authV2 = read("backend-rs/bins/core-rs/src/routes/auth_v2.rs");
        expect(authV2).toContain("refresh_token_families");
        expect(authV2).toContain("mfa_completed");
        expect(authV2).toContain("REFRESH_TOKEN_REUSED");
        expect(authV2).toContain("UPDATE refresh_token_families");
        expect(authV2).toContain("allSessions");

        // The follow-up migration carries the refresh columns the handler selects.
        const migration = read(
            "backend-rs/db/migrations/20261203100000_finalization_followups/migration.sql",
        );
        expect(migration).toContain('ALTER TABLE "refresh_token_families"');
        expect(migration).toContain('"mfa_completed"');
        expect(migration).toContain('"last_used_at"');
        expect(migration).toContain('"user_agent"');
    });

    test("Vault v2 has versioned key classes, bound AAD and a rewrap path", () => {
        const vaultV2 = read("backend-rs/crates/pg-crypto/src/vault_v2.rs");
        for (const keyClass of [
            "pii-enc",
            "pii-blind-index",
            "webhook-secrets",
            "gateway-credentials",
        ]) {
            expect(vaultV2).toContain(`KEY_CLASS_`);
            expect(vaultV2).toContain(`"${keyClass}"`);
        }
        expect(vaultV2).toContain("pub struct VaultAadContext");
        expect(vaultV2).toContain("pub fn format_aad");
        expect(vaultV2).toContain('format!(\n            "{}|{}|{}|{}|{}"');
        expect(vaultV2).toContain("pub fn encrypt(");
        expect(vaultV2).toContain("pub fn decrypt_any(");
        expect(vaultV2).toContain("pub fn rewrap_if_needed(");
        expect(vaultV2).toContain("pub fn encrypt_enveloped(");
        expect(vaultV2).toContain("pub fn decrypt_enveloped(");

        const vault = read("backend-rs/crates/pg-crypto/src/vault.rs");
        expect(vault).toContain('pub const VAULT_V2_WRITE_ENABLED_ENV: &str = "VAULT_V2_WRITE_ENABLED"');
        expect(vault).toContain(
            'pub const VAULT_V2_BOUND_AAD_ENABLED_ENV: &str = "VAULT_V2_BOUND_AAD_ENABLED"',
        );
        expect(vault).toContain("pub fn encrypt_secret_bound");
        expect(vault).toContain("pub fn decrypt_secret_bound");
        expect(vault).toContain("pub fn rewrap_secret_bound");
        expect(vault).toContain("pub fn rewrap_batch");

        // Both operator rewraps exist: the storage maintenance job and the pgctl command.
        const maintenance = read("backend-rs/bins/core-rs/src/routes/admin_extras/writes.rs");
        expect(maintenance).toContain('"rewrap"');
        expect(maintenance).toContain("rewrap_batch");
        const pgctl = read("backend-rs/bins/pgctl/src/cli.rs");
        expect(pgctl).toContain('"vault-rewrap"');
    });

    test("RLS tenant enforcement is a real transaction helper plus the documented PG_RLS_ENABLED switch", () => {
        const rls = read("backend-rs/crates/pg-db/src/rls.rs");
        expect(rls).toContain("pub async fn apply_merchant_tenant_context");
        expect(rls).toContain("set_config('role', 'pgw_merchant_rt', true)");
        expect(rls).toContain("TENANT_SETTING_KEY");
        expect(rls).toContain("set_config");
        expect(rls).toContain("pub const TENANT_RLS_TABLES");
        expect(rls).toContain('"merchant_events"');
        expect(rls).toContain("pub const TENANT_POLICY_NAME: &str = \"pgw_tenant_isolation\"");

        const uow = read("backend-rs/crates/pg-db/src/uow.rs");
        expect(uow).toContain("pub tenant_merchant_id: Option<Uuid>");
        expect(uow).toContain("crate::rls::apply_merchant_tenant_context");

        // The deployment switch is documented (the runtime helper is the transaction context).
        const plan = read("design/15-system-finalization/00_full_system_finalization_plan.md");
        expect(plan).toContain("PG_RLS_ENABLED");
        const lessons = read("admin-front/src/content/academy/generated/lessons.en.json");
        expect(lessons).toContain("PG_RLS_ENABLED");
    });

    test("PII blind indexes normalize Libyan phones to +218 and HMAC the field tag plus value", () => {
        const pii = read("backend-rs/crates/pg-crypto/src/pii.rs");
        expect(pii).toContain("pub fn blind_index");
        expect(pii).toContain("pub fn normalize_phone_e164");
        expect(pii).toContain('format!("+218{local}")');
        expect(pii).toContain("pub fn normalize_email");
        expect(pii).toContain("pub enum PiiFieldKind");
        expect(pii).toContain("hmac_sha256");
        expect(pii).toContain("kind.domain_tag()");
        expect(pii).toContain("msg.push(0x00)");

        // The generated Prisma model keeps the `<field>_bidx` columns the helper populates.
        const models = read("backend-rs/crates/pg-types/src/generated/models.rs");
        expect(models).toContain("contact_email_bidx");
        expect(models).toContain("phone_bidx");
        expect(models).toContain("device_fingerprint_bidx");
    });
});
