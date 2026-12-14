# Mandatory Deployment State Backup, Google Drive Mirror & Pre-Deploy Restore Drill Plan

**Date:** 2026-12-14  
**Status:** FUTURE (Approved Implementation Blueprint)  
**Primary Crates & Surfaces:** `backend-rs/crates/pg-deploy-config`, `backend-rs/bins/pgctl`, `deploy/deploy.sh`, `deploy/deploy.env.example`, `.github/workflows/fresh.yml`, `project-design/parts/07-deploy/**`  
**Canonical Destination Parts (on implementation):** `deploy.topology` (`00-topology-and-config.md`), `deploy.pki` (`02-pki.md`), `deploy.pipeline` (`04-pipeline.md`), `deploy.backup` (`06-backup-daemon.md`), `deploy.health` (`07-health-rollback-and-recovery.md`), `deploy.engine-audit` (`09-engine-audit-and-optimization.md`)

---

## 1. Executive Summary & Problem Statement

A `deploy.env` (or `pgctl.toml`) file **alone is not the complete deployment state**. Four irreplaceable control-host artifacts live outside a minimal `.env` template and only exist on the machine that executed `pgctl up`:

1. **Internal mTLS PKI (`<env_dir>/pki/` or `[tls].pki_dir`):** `internal-ca.key`, `intermediate-ca.key`, root/intermediate certificates, `crl.pem`/`root-crl.pem`, `inventory.json`, `revoked.json`, and issued service/storage leaves. Target hosts never receive `internal-ca.key` (`deploy.pki` invariant). Losing `pki/` forces `--rotate-certs` during a maintenance window and breaks external mTLS consumers holding old leaves.
2. **Control-Host Secret State (`.pgctl-state/<DEPLOY_NAME>/`):** `generated-secrets.env`, `secrets.env`, `secrets.age`, `secrets.agekey`, `secrets.agepub`, and `compiled.pgctl.toml`.
3. **Silent Data-Loss Foot-Gun (`AUTO_GENERATE_MISSING_SECRETS=true`):** When data-encrypting keys (`KMS_MASTER_KEY` / `KMS_KEYS_JSON`, `OBJECT_STORAGE_KEK_KEYRING`, `BACKUP_ENCRYPTION_KEY_HEX`, `SESSION_SIGNING_ED25519_SEED`) were omitted from `deploy.env` and auto-generated into `.pgctl-state/<name>/generated-secrets.env`, moving to a new control host without `.pgctl-state/` silently mints fresh keys. Vault-encrypted PostgreSQL columns, shared object-storage blobs (`pgos1`), and **even the server's own encrypted `PGBKv3` backups** become permanently undecryptable.
4. **Pinned Fleet Trust & Release Lineage:** `known_hosts` and the deployed git commit/tag + `manifest.json` checksums.

### Core Architectural Guarantees

This plan embeds a mandatory, fail-closed **Control-Host State Backup + Google Drive Mirror + Two-Leg Pre-Deploy Restore Drill** directly into `pgctl`:

1. **Default-On in All Environments (Development, Test, Staging, and Production):**
   `[state_backup].enabled` (`DEPLOY_STATE_BACKUP_ENABLED`) defaults to **`true`** in `PgctlConfig::default()`, `deploy/deploy.env.example`, and every `pgctl env init` preset (`single-server`/`development`, `staging`, `production-ha`). Development uses the exact same backup-and-drill muscle memory as production by default.
2. **Identical Local + Google Drive Passphrase-Encrypted Archive (Zero Extra Key Files to Lose):**
   `pgctl` packages all control-host deployment state into a deterministic `.tar.zst` archive and encrypts it client-side with `age::scrypt` using one memorable operator passphrase (`DEPLOY_STATE_BACKUP_PASSPHRASE`). The **exact same `.tar.zst.age` ciphertext bytes** are written to the local backup directory (mode `0600`) **and** uploaded to Google Drive API v3.
   - Daily automation is non-interactive because `DEPLOY_STATE_BACKUP_PASSPHRASE` lives in the local `0600` `deploy.env` / secret store.
   - Total laptop loss requires **only** Google Drive access + typing that one memorable passphrase into `pgctl state restore --from-gdrive` — there is **no separate `.key` or `.agekey` file** that could be forgotten or lost, while a Google Drive breach alone never exposes plaintext `KMS_MASTER_KEY` or `internal-ca.key`.
3. **Dual Google Drive OAuth 2.0 Credential Support (Zero External CLI Dependencies):**
   Google Drive API v3 rejects file uploads authenticated with a plain public API key (`AIza...`). `pgctl` implements native Rust HTTPS OAuth 2.0 (`reqwest` + `rustls` + `jsonwebtoken`) supporting **both**:
   - **Google Cloud Service Account JSON** (headless servers, CI runners, Google Workspace Shared Drives), and
   - **OAuth 2.0 Client ID + Client Secret + Refresh Token** (personal Google Drive accounts, provisioned once via a built-in `pgctl state gdrive-auth` loopback PKCE helper).
   If an operator supplies a raw `AIza...` public API key (or `GOOGLE_DRIVE_API_KEY`), config validation fails closed with `STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED` and exact setup instructions.
4. **Mandatory Two-Leg Pre-Deployment Restore Drill (Fail-Closed Before Any Remote Host Mutation):**
   - **Leg A — Control-Host Bundle Round-Trip Drill (Fresh & Update, Dev & Prod):** Runs at **Stage 6b** (after Stage 5 PKI issuance/rotation and Stage 6 release packaging, **before** Stage 7 touches any remote host). `pgctl` downloads the uploaded `.tar.zst.age` back from Google Drive into an isolated `0700` temporary scratch directory, verifies ciphertext SHA-256 equality with the local copy, decrypts with the passphrase, verifies every file's SHA-256 and Unix mode against `bundle-manifest.json`, validates restored config/secrets, decrypts restored `secrets.age` with restored `secrets.agekey`, asserts byte-for-byte invariance of all data keys, and runs `pgctl pki verify` on the restored `pki/` tree before wiping the scratch directory.
   - **Leg B — Server-Side Live Platform Backup & Scratch Restore Drill (Update Deploys):** Runs at **Stage 6c** on `update` deployments when `services.backup.enabled = true` (before Stage 7 mutates any target host when `pg-backup-daemon` is active; coordinated with Stage 12 so migrations never double-backup). Triggers `POST /v1/backups/trigger` (`target="all", kind="full"`) followed by `POST /v1/drills/run` (`{"latest": true}`), polling `/v1/runs` and `/v1/drills` until both report `PASSED` (`0.0000` double-entry ledger drift, `0` sharded balance mismatches, intact audit hash chain, and object-storage active-manifest + KEK decryption parity).
5. **Production Hard Refusals & Fast-Dev Receipt Caching:**
   - **Production (`environment = "production"`):** Hard-refuses `AUTO_GENERATE_MISSING_SECRETS=true` (at `.env` compilation, TOML validation, state-dir loading, and `pgctl up` orchestration — never generating secrets in memory and never loading `.pgctl-state/<name>/generated-secrets.env`), missing data keys, `DEPLOY_STATE_BACKUP_ENABLED=false`, `--skip-state-backup`, and `--skip-pre-deploy-drill` (`EXIT_PRECONDITION = 3`; **no** `--i-know-what-i-am-doing` bypass). Even in `development`, `AUTO_GENERATE_MISSING_SECRETS=true` **never** auto-generates `DEPLOY_STATE_BACKUP_PASSPHRASE` or `DEPLOY_STATE_GDRIVE_*`.
   - **Fast Dev (`pgctl up --fast`, already forbidden in production):** Reuses `.pgctl-state/<name>/last-state-backup-receipt.json` (up to `24h`) **only** when the composite `state_fingerprint_sha256` (`.env` + secrets + `pki/` + `known_hosts`) and local `.tar.zst.age` SHA-256 are unchanged; any secret, `.env`, PKI, or host-key change triggers a full backup + Drive upload + bundle restore drill automatically.
6. **Zero-Bypass Missing-Input Contract for AI Agents ("Ask, Never Over-Pass"):**
   - Whenever any prerequisite is missing or fails preflight in **any** environment (e.g., `DEPLOY_SUDO_PASSWORD` / `PGCTL_SUDO_PASSWORD`, Google Drive credentials/folder ID, `DEPLOY_STATE_BACKUP_PASSPHRASE`, `DEPLOY_SSH_KEY_PATH`, `known_hosts`, `pki/` CA match, or required secrets), `pgctl` emits a structured `[INPUT_REQUIRED]` error with an explicit `ACTION_FOR_AGENT: STOP` directive, refuses `--skip-*` / `--rotate-certs` / `--allow-migration-without-backup` flags when invoked from an AI agent environment (`AGENT_BYPASS_FORBIDDEN`), and `AGENTS.md` + `.opencode/**` strictly mandate that the agent **pause and ask the user** for the missing credential rather than disabling flags, inventing dummy secrets, or passing skip overrides.

---

## 2. Pipeline Architecture & Data Flow

```text
pgctl up (.env / pgctl.toml)
 │
 ├─► Stage 1: Load & Validate
 │     • Enforce PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS & PRODUCTION_DATA_KEY_REQUIRED
 │     • Enforce [state_backup] enabled (default=true in dev/test/staging/prod; mandatory in prod)
 │     • Validate passphrase strength (>=16 chars, non-weak) & Google Drive OAuth config
 │
 ├─► Stage 2: Deep Preflight (SSH + PKI Identity + Google Drive Readiness)
 │     • Existing SSH, sudo, telemetry, and remote-vs-local internal-ca.crt identity checks
 │     • NEW P3 probe: check local backup dir permissions/disk + exchange Google OAuth token +
 │       GET /drive/v3/files/{folderId}?supportsAllDrives=true (verify !trashed & canAddChildren)
 │
 ├─► Stage 3–4: Mode/Resource Plan + Local Artifact Build (no remote mutations)
 │
 ├─► Stage 5: Internal PKI (local pki init / pki issue / --rotate-certs)
 │     • Finalizes <pki>/ tree on control host before backup so brand-new or rotated CAs are captured!
 │
 ├─► Stage 6: Local Release Package & Manifest
 │
 ├─► Stage 6b [NEW HARD GATE]: Control-Host State Backup & Google Drive Round-Trip Restore Drill
 │     1. Build deterministic bundle (.tar.zst): deploy.env, deploy.hydrated.env, pki/, pgctl-state/,
 │        known_hosts, release-ref.json, bundle-manifest.json
 │     2. Encrypt with age::scrypt(DEPLOY_STATE_BACKUP_PASSPHRASE) -> <local_dir>/<stem>.tar.zst.age (0600)
 │     3. Upload identical .tar.zst.age bytes to Google Drive API v3 -> verify remote size & checksum
 │     4. Download newly created fileId BACK from Google Drive into 0700 tempfile::tempdir()
 │     5. Verify downloaded SHA-256 == local SHA-256, decrypt with passphrase, unpack safely
 │     6. Verify manifest hashes/modes, config/secrets validation, AgeStore decrypt, data-key equality,
 │        and full `pgctl pki verify` on restored scratch pki/
 │     7. Zeroize buffers, destroy scratch dir, write last-state-backup-receipt.json, prune old copies
 │     ✘ ANY FAILURE ABORTS WITH EXIT_PRECONDITION (3) BEFORE STAGE 7 TOUCHES ANY REMOTE HOST
 │
 ├─► Stage 6c [NEW HARD GATE ON UPDATE]: Pre-Deploy Live Server Backup & Scratch Restore Drill
 │     • When fleet_mode == Update && services.backup.enabled && pg-backup-daemon active:
 │       1. POST /v1/backups/trigger {"target":"all","kind":"full"} -> poll /v1/runs == PASSED
 │       2. POST /v1/drills/run {"latest":true} -> poll /v1/drills == PASSED (0.0000 drift, audit chain,
 │          shard parity, object-storage manifest + KEK sample decrypt)
 │     ✘ ANY FAILURE ABORTS BEFORE STAGE 7 MUTATES PACKAGES, CONFIG, SCHEMA, OR BINARIES
 │
 └─► Stages 7–16: Remote Bootstrap/Firewall -> Storage -> Aux -> Upload -> Units ->
                  Migrate/Seed (reuses Stage 6c backup proof when storage unchanged) ->
                  Nginx/UAT -> Handoff -> Verify -> Watch
```

---

## 3. Configuration Model, `.env` Keys & Validation (`pg-deploy-config`)

### 3.1 TOML Model Additions (`backend-rs/crates/pg-deploy-config/src/model.rs`)

Add `pub state_backup: StateBackupConfig` to `PgctlConfig` (`#[serde(default)]`, `deny_unknown_fields` preserved on all tables):

```rust
/// How `pgctl` authenticates to Google Drive API v3.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum GdriveAuthMode {
    /// Infer from configured fields: Service Account if JSON path/secret is set, else OAuth refresh token.
    #[default]
    Auto,
    /// Google Cloud Service Account JSON key (`RS256` JWT assertion exchange).
    ServiceAccount,
    /// OAuth 2.0 Desktop/Web Client ID + Client Secret + Refresh Token (`pgctl state gdrive-auth`).
    OauthRefreshToken,
}

/// `[state_backup.gdrive]`: mandatory off-device Google Drive mirror settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct GdriveBackupConfig {
    /// Credential flow (`auto`, `service-account`, `oauth-refresh-token`).
    pub auth_mode: GdriveAuthMode,
    /// Target Google Drive folder ID (Shared Drive folder or personal Drive folder).
    pub folder_id: Option<String>,
    /// Number of encrypted state bundles retained in Google Drive for this `deployment.name` (`0` = keep all).
    pub retention_count: u32,
    /// Path on the control host to a `0600` Google Cloud Service Account JSON file.
    pub service_account_json_path: Option<String>,
    /// `secret:<name>` reference holding inline Service Account JSON (useful for CI secrets).
    pub service_account_json: Option<String>,
    /// OAuth 2.0 Client ID (non-secret identifier).
    pub oauth_client_id: Option<String>,
    /// `secret:<name>` reference to the OAuth 2.0 Client Secret.
    pub oauth_client_secret: Option<String>,
    /// `secret:<name>` reference to the OAuth 2.0 Refresh Token.
    pub oauth_refresh_token: Option<String>,
    /// Non-production test seam overriding `https://www.googleapis.com` & `https://oauth2.googleapis.com`.
    /// Hard-refused when `deployment.environment == Production`.
    pub endpoint_override: Option<String>,
}

impl Default for GdriveBackupConfig {
    fn default() -> Self {
        Self {
            auth_mode: GdriveAuthMode::Auto,
            folder_id: None,
            retention_count: 30,
            service_account_json_path: None,
            service_account_json: None,
            oauth_client_id: None,
            oauth_client_secret: None,
            oauth_refresh_token: None,
            endpoint_override: None,
        }
    }
}

/// `[state_backup]`: control-host deployment environment backup & pre-deploy restore drill policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct StateBackupConfig {
    /// Enabled by default in ALL environments (`production`, `staging`, `development`, `test`).
    /// Setting `false` is a validation error in `production`.
    pub enabled: bool,
    /// Local directory on the operator device receiving `<stem>.tar.zst.age` (`0600`) + `.receipt.json`.
    /// Defaults (when `None`) to `<config_parent_dir>/.pgctl-backups/<deployment.name>`.
    pub local_dir: Option<String>,
    /// Number of encrypted bundles retained locally (minimum `1`, default `20`).
    pub local_retention_count: u32,
    /// `secret:<name>` reference to the memorable passphrase used with `age::scrypt`.
    pub passphrase: Option<String>,
    /// Require a passing live `backup-daemon-rs` backup + scratch restore drill before `update` deploys.
    /// Defaults to `true`; setting `false` is a validation error in `production`.
    pub require_server_drill_on_update: bool,
    /// Maximum receipt age (hours) eligible for `--fast` reuse when control-host state hash is unchanged.
    pub fast_reuse_max_age_hours: u32,
    /// Google Drive off-device mirror configuration.
    pub gdrive: GdriveBackupConfig,
}

impl Default for StateBackupConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            local_dir: None,
            local_retention_count: 20,
            passphrase: None,
            require_server_drill_on_update: true,
            fast_reuse_max_age_hours: 24,
            gdrive: GdriveBackupConfig::default(),
        }
    }
}
```

### 3.2 Secret Registry Additions (`backend-rs/crates/pg-deploy-config/src/secrets_registry.rs`)

Add four variants to `SecretId` and wire them into `SECRET_FIELDS` / `is_secret_key` / `validate_secrets`:

| `SecretId` Variant | `ref_stem()` (`secret:<stem>`) | `.env` Key (`store_key()`) | Aliases |
| :--- | :--- | :--- | :--- |
| `DeployStateBackupPassphrase` | `deploy_state_backup_passphrase` | `DEPLOY_STATE_BACKUP_PASSPHRASE` | — |
| `DeployStateGdriveServiceAccountJson` | `deploy_state_gdrive_service_account_json` | `DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON` | — |
| `DeployStateGdriveOauthClientSecret` | `deploy_state_gdrive_oauth_client_secret` | `DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET` | — |
| `DeployStateGdriveOauthRefreshToken` | `deploy_state_gdrive_oauth_refresh_token` | `DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN` | — |

### 3.3 `.env` Key Mapping (`backend-rs/crates/pg-deploy-config/src/import_env.rs`)

Register every key in `ENV_KEY_MAP` and implement `import_state_backup`:

| `.env` Key | `pgctl.toml` Path | Default | Notes |
| :--- | :--- | :--- | :--- |
| `DEPLOY_STATE_BACKUP_ENABLED` | `state_backup.enabled` | `true` | Default `true` in **development**, test, staging, and production |
| `DEPLOY_STATE_BACKUP_LOCAL_DIR` | `state_backup.local_dir` | `<env_dir>/.pgctl-backups/<name>` | Local `0700` dir holding `0600` `.tar.zst.age` copies |
| `DEPLOY_STATE_BACKUP_LOCAL_RETENTION_COUNT` | `state_backup.local_retention_count` | `20` | Minimum `1` |
| `DEPLOY_STATE_BACKUP_PASSPHRASE` | `state_backup.passphrase` | — (required) | Extracted to `secret:deploy_state_backup_passphrase`; never written in TOML |
| `DEPLOY_STATE_REQUIRE_SERVER_DRILL` | `state_backup.require_server_drill_on_update` | `true` | Mandatory `true` in `production` when `services.backup.enabled = true` |
| `DEPLOY_STATE_FAST_REUSE_MAX_AGE_HOURS` | `state_backup.fast_reuse_max_age_hours` | `24` | Used only by non-prod `pgctl up --fast` |
| `DEPLOY_STATE_GDRIVE_AUTH_MODE` | `state_backup.gdrive.auth_mode` | `auto` | `auto` \| `service-account` \| `oauth-refresh-token` |
| `DEPLOY_STATE_GDRIVE_FOLDER_ID` | `state_backup.gdrive.folder_id` | — (required) | Drive folder ID (never a full URL; importer strips `https://drive.google.com/drive/folders/<id>` cleanly or rejects malformed IDs) |
| `DEPLOY_STATE_GDRIVE_RETENTION_COUNT` | `state_backup.gdrive.retention_count` | `30` | `0` disables remote pruning |
| `DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH` | `state_backup.gdrive.service_account_json_path` | — | Path to `0600` Service Account `.json` on control host |
| `DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON` | `state_backup.gdrive.service_account_json` | — | Inline JSON secret for headless CI (`secret:deploy_state_gdrive_service_account_json`) |
| `DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID` | `state_backup.gdrive.oauth_client_id` | — | OAuth 2.0 Client ID |
| `DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET` | `state_backup.gdrive.oauth_client_secret` | — | Extracted to `secret:deploy_state_gdrive_oauth_client_secret` |
| `DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN` | `state_backup.gdrive.oauth_refresh_token` | — | Extracted to `secret:deploy_state_gdrive_oauth_refresh_token` |
| `DEPLOY_STATE_GDRIVE_ENDPOINT_OVERRIDE` | `state_backup.gdrive.endpoint_override` | — | Hermetic test mock URL; forbidden in `production` |

**Trap Guard for Raw `GOOGLE_DRIVE_API_KEY` / `DEPLOY_STATE_GDRIVE_API_KEY`:**
Operators frequently paste a Google Cloud Console public API key (`AIzaSy...`). In `import_state_backup`, consume `GOOGLE_DRIVE_API_KEY` and `DEPLOY_STATE_GDRIVE_API_KEY` (marking them secret so their value is never echoed in warnings!) and emit blocking error `codes::STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED`:
> `"Google Drive API v3 does not allow private file uploads with a public API key (AIza...). Configure OAuth 2.0 via 'pgctl state gdrive-auth --env <path>' (personal Google Drive) or set DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH (Service Account + Shared Drive)."`

### 3.4 Starter Templates (`generate_env_template` & `deploy/deploy.env.example`)

Update all three presets in `import_env.rs::generate_env_template` (`EnvPreset::SingleServer`, `EnvPreset::Staging`, `EnvPreset::ProductionHa`), `deploy/deploy.env.example`, and `backend-rs/crates/pg-deploy-config/tests/fixtures/deploy.env.example`:

- **In `EnvPreset::SingleServer` (`DEPLOY_ENV=development`)** and **`EnvPreset::Staging`:**
  Include the active block with `DEPLOY_STATE_BACKUP_ENABLED=true`:
  ```dotenv
  # Mandatory Control-Host State Backup & Google Drive Mirror (default-on in dev, staging & prod)
  # Identical passphrase-encrypted .tar.zst.age archive saved locally and mirrored to Google Drive,
  # verified via round-trip restore drill before deployment. Run `pgctl state gdrive-auth` once for OAuth.
  DEPLOY_STATE_BACKUP_ENABLED=true
  DEPLOY_STATE_BACKUP_PASSPHRASE=
  DEPLOY_STATE_GDRIVE_FOLDER_ID=
  # Auth option A (personal Google Drive — populate via `pgctl state gdrive-auth --env deploy/deploy.env`):
  # DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID=
  # DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET=
  # DEPLOY_STATE_GDRIVE_OAUTH_REFRESH_TOKEN=
  # Auth option B (headless / CI / Workspace Shared Drive):
  # DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH=~/.config/pgctl/gdrive-sa.json
  ```
- **In `EnvPreset::ProductionHa` (`DEPLOY_ENV=production`):**
  Same block (`DEPLOY_STATE_BACKUP_ENABLED=true`, `DEPLOY_STATE_REQUIRE_SERVER_DRILL=true`, `AUTO_GENERATE_MISSING_SECRETS=false`) with explicit comments stating both are non-bypassable in production.

> **Important Test Compatibility Note:** Existing unit tests in `pg-deploy-config` and `pgctl` construct minimal `PgctlConfig` or `.env` strings in memory to test unrelated rules (ports, HBA, Redis, Nginx, etc.). Keep `PgctlConfig::default()` setting `state_backup.enabled = true`, and review existing fixture helpers (`fn config()` in `pg-deploy-config/src/validate.rs`, `pgctl/src/preflight.rs`, `pgctl/src/config_load.rs`):
> - Update shared valid baseline test helpers to either populate valid mock `state_backup` references (`passphrase = Some("secret:deploy_state_backup_passphrase")`, `gdrive.folder_id = Some("1AbCdEfGhIjKlMnOpQrStUvWxYz012345")`, `gdrive.service_account_json = Some("secret:deploy_state_gdrive_service_account_json")`) **or** explicitly set `DEPLOY_STATE_BACKUP_ENABLED=false` in non-production unit fixtures that specifically test unrelated single-key `.env` snippets — while adding dedicated tests proving `PgctlConfig::default()` and `generate_env_template(EnvPreset::SingleServer)` have `state_backup.enabled == true` and fail validation until Google Drive + passphrase are supplied!

### 3.5 Validation Codes & Rules (`problem.rs` & `validate.rs`)

Add these stable problem codes to `pg_deploy_config::problem::codes`:

| Code | Severity | Condition |
| :--- | :--- | :--- |
| `PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS` | Error | `config.is_production() && config.deployment.auto_generate_missing_secrets` |
| `PRODUCTION_DATA_KEY_REQUIRED` | Error | `config.is_production()` and any active data key is unset (`services.core.kms_master_key`, `object_storage.kek` when vault active, `backup.encryption_key` when backup active, `services.core.session_signing_ed25519_seed` when `session_signing_v2_enabled`) |
| `PRODUCTION_REQUIRES_STATE_BACKUP` | Error | `config.is_production() && !config.state_backup.enabled` |
| `PRODUCTION_REQUIRES_SERVER_DRILL` | Error | `config.is_production() && config.backup_active() && !config.state_backup.require_server_drill_on_update` |
| `STATE_BACKUP_PASSPHRASE_REQUIRED` | Error | `state_backup.enabled` and `state_backup.passphrase` is `None` or missing from the secret map |
| `STATE_BACKUP_PASSPHRASE_MUST_BE_REFERENCE` | Error | `state_backup.passphrase` is a literal string rather than `secret:<name>` |
| `STATE_BACKUP_PASSPHRASE_WEAK` | Error | Resolved passphrase is `< 16` Unicode scalar chars, `< 12` distinct chars/low entropy, or matches `weak_secret_reason()` (blocking **Error**, not Warning, because the encrypted bundle is stored in third-party cloud storage) |
| `STATE_BACKUP_GDRIVE_FOLDER_REQUIRED` | Error | `state_backup.enabled` and `gdrive.folder_id` is empty or contains invalid characters (must match `^[A-Za-z0-9_-]{10,128}$` after optional Drive folder URL extraction) |
| `STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE` | Error | `state_backup.enabled` and neither Service Account (`service_account_json_path` or `service_account_json`) nor complete OAuth 2.0 (`oauth_client_id` + `oauth_client_secret` + `oauth_refresh_token`) is configured/resolved for the selected `auth_mode` |
| `STATE_BACKUP_GDRIVE_AUTH_AMBIGUOUS` | Warning | `auth_mode == Auto` and *both* Service Account and OAuth refresh token are populated (document that Service Account wins unless `auth_mode` is explicit) |
| `STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED` | Error | `GOOGLE_DRIVE_API_KEY`, `DEPLOY_STATE_GDRIVE_API_KEY`, or any `AIza[0-9A-Za-z_-]{30,}` value is supplied |
| `STATE_BACKUP_ENDPOINT_OVERRIDE_FORBIDDEN` | Error | `config.is_production() && state_backup.gdrive.endpoint_override.is_some()` |
| `STATE_BACKUP_RETENTION_INVALID` | Error | `state_backup.local_retention_count == 0` or `state_backup.fast_reuse_max_age_hours > 168` |

### 3.6 Multi-Layer Hard Prohibition of `AUTO_GENERATE_MISSING_SECRETS=true` in Production

Currently `compile_env` (`backend-rs/crates/pg-deploy-config/src/import_env.rs:3447`) executes `if config.deployment.auto_generate_missing_secrets { ... }` *before* calling `validate(&config)`, and `load_from_env` (`backend-rs/bins/pgctl/src/config_load.rs:265`) merges an existing `.pgctl-state/<name>/generated-secrets.env` unconditionally. Both create subtle hazards if a production file accidentally sets `AUTO_GENERATE_MISSING_SECRETS=true` or inherits a leftover `.pgctl-state/` directory.

Close every layer simultaneously:

1. **In-Memory `.env` Compilation Guard (`import_env.rs::compile_env`):**
   - Change `if config.deployment.auto_generate_missing_secrets` to:
     ```rust
     if config.deployment.auto_generate_missing_secrets && !config.is_production() {
         // Auto-generate ephemeral dev/staging DB, Redis, KMS, KEK, backup keys ONLY outside production.
     }
     ```
   - Because `Environment::default()` is `Environment::Production`, omitting `DEPLOY_ENV` also suppresses secret auto-generation.
   - Because no secrets are synthesized in memory when `config.is_production()`, `validate(&config)` and `validate_secrets(&config, &secrets)` immediately report **both** `PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS` **and** every missing data key / password (`PRODUCTION_DATA_KEY_REQUIRED`) in a single diagnostic pass instead of masking missing keys.
   - **Never Auto-Generate State-Backup Credentials in ANY Environment:** Even when `!config.is_production()` and `AUTO_GENERATE_MISSING_SECRETS=true` (`development` / `staging`), `compile_env` **must never** auto-generate `DEPLOY_STATE_BACKUP_PASSPHRASE` or any `DEPLOY_STATE_GDRIVE_*` secret. Minting an unmemorized random passphrase would permanently lock the operator out of their Google Drive backup upon device loss.

2. **Declarative Config Validation (`validate.rs::validate`):**
   - Applies identically to `.env` (`AUTO_GENERATE_MISSING_SECRETS=true`) and `pgctl.toml` (`[deployment] auto_generate_missing_secrets = true`):
     ```rust
     if config.is_production() && config.deployment.auto_generate_missing_secrets {
         problems.push(ConfigProblem::error(
             codes::PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS,
             "deployment.auto_generate_missing_secrets",
             "AUTO_GENERATE_MISSING_SECRETS=true is strictly forbidden in production; declare all data keys and service credentials explicitly in deploy.env or secrets.age so a fresh control host can never silently mint new keys",
         ));
     }
     ```

3. **State-Directory Loader & Persistence Guard (`pgctl/src/config_load.rs`):**
   - In `load_from_env`: inspect `DEPLOY_ENV` before reading `.pgctl-state/<name>/generated-secrets.env`. When `DEPLOY_ENV` is `"production"` (or unset/empty, which defaults to `production`), **refuse to load `generated-secrets.env`** — if `gen_path.exists()`, return `Err(LoadError::SecretsPrecondition(...))` instructing the operator to move real secret values into `deploy.env` (or `secrets.age`) and remove `generated-secrets.env`.
   - In `LoadedDeployment::persist_generated_secrets`: if `self.config.is_production()`, assert `self.generated_secrets.is_empty()` and return an error rather than ever creating `generated-secrets.env` for a production target.

4. **Orchestrator Non-Bypassability (`pgctl/src/orchestrate.rs` & `deploy/deploy.sh`):**
   - Stage 1 rejects any `Severity::Error` finding before Stage 2 (`preflight`) or `persist_generated_secrets()` runs (`orchestrate.rs:787-814`), and **neither `--i-know-what-i-am-doing` nor `--skip-preflight` can bypass `PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS`**.

---

## 4. Encrypted Bundle Format & Cryptography (`pgctl/src/state_backup/bundle.rs`)

### 4.1 Archive Contents & Directory Layout

Before encryption, `pgctl` stages a clean `0700` temporary tree and packs it into a deterministic zstd-compressed POSIX tar archive (`tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --zstd` or in-process deterministic tar + `zstd` matching `release/build.rs`):

```text
bundle-manifest.json
source/
  deploy.env                        # (mode 0600) Verbatim operator source .env (or pgctl.toml when TOML-driven)
  deploy.hydrated.env               # (mode 0600) Self-contained recovery .env with all generated secrets inlined
                                    #             and AUTO_GENERATE_MISSING_SECRETS=false
pki/                                # (dir 0700) Complete snapshot of resolved [tls].pki_dir
  internal-ca.crt                   # (0644)
  internal-ca.key                   # (0600) Root CA private key — NEVER leaves control host except encrypted here
  intermediate-ca.crt               # (0644)
  intermediate-ca.key               # (0600) Intermediate CA private key
  ca-chain.crt                      # (0644)
  crl.pem                           # (0644)
  root-crl.pem                      # (0644, when present)
  inventory.json                    # (0644)
  revoked.json                      # (0644, when present)
  <leaf>.crt                        # (0644, every issued server/client/db-role/sentinel/patroni leaf)
  <leaf>.key                        # (0600, every leaf private key)
pgctl-state/                        # (dir 0700) Control-host state under .pgctl-state/<deploy_name>/
  compiled.pgctl.toml               # (0600, contains only secret:<name> references, never values)
  generated-secrets.env             # (0600, when present)
  secrets.env                       # (0600)
  secrets.age                       # (0600)
  secrets.agekey                    # (0600)
  secrets.agepub                    # (0644)
  plan.json                         # (0600, when present)
  resource-plan.json                # (0600, when present)
ssh/
  known_hosts                       # (0600, pinned fleet host keys when known_hosts exists)
release/
  release-ref.json                  # (0644) Git commit, tag, dirty status, release_id, schema bounds
```

**Explicit Exclusions (Size & Boundary Hygiene):**
- Exclude `.pgctl-state/<name>/releases/**` and `.pgctl-state/<name>/fast-tmp/**` (compiled 45+ MB binaries and portal bundles are build artifacts reproducible from `release-ref.json`, keeping each state bundle ~40–200 KiB and making upload + round-trip download drills finish in `< 2 seconds`).
- Exclude `.pgctl-state/<name>/last-state-backup-receipt.json` and `checkpoints.json` (run-ephemeral cursors; excluding them keeps `state_fingerprint_sha256` idempotent across runs).
- Do **not** silently slurp external `~/.ssh/id_*` private keys outside the deployment directories. Instead, `bundle-manifest.json` records the configured `ssh_key` path hints and public key fingerprints (when `.pub` exists) so `pgctl state restore` reminds the operator which SSH key path `deploy.env` expects (`deploy_sudo_password` is already inside `secrets.age`).

### 4.2 Hydrated `.env` Generation (`source/deploy.hydrated.env`)

To neutralize the `AUTO_GENERATE_MISSING_SECRETS=true` trap permanently even in `development` and `staging`:
1. Start from the parsed `deploy.env` lines (preserving comments and key ordering).
2. Force `AUTO_GENERATE_MISSING_SECRETS=false`.
3. For every secret in `LoadedDeployment.generated_secrets` (and every resolved `SecretId` referenced by `compiled.pgctl.toml` whose `.env` key was blank or omitted), append/fill `<CANONICAL_ENV_KEY>=<resolved_value>` under a `# Materialized durable secrets (pgctl state backup)` section.
4. On recovery, the operator can either restore the original `deploy.env` + `.pgctl-state/` (identical behavior) or promote `deploy.hydrated.env` so no secret is ever implicit again.

### 4.3 `bundle-manifest.json` Schema

`bundle-manifest.json` contains **zero secret values** (only secret key names and SHA-256 fingerprints):

```json
{
  "format_version": 1,
  "bundle_id": "pg-prod-production-20261214T143514Z-76f03d58",
  "deployment_name": "pg-prod",
  "environment": "production",
  "created_at_unix": 1797258914,
  "git_commit": "76f03d58",
  "git_tag": "v0.1.0",
  "git_dirty": false,
  "release_id": "v0.1.0-76f03d58",
  "state_fingerprint_sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
  "pki": {
    "internal_ca_sha256": "...",
    "intermediate_ca_sha256": "...",
    "leaf_count": 19
  },
  "secrets_inventory": {
    "count": 16,
    "names": ["AUDIT_DB_PASSWORD", "BACKUP_ENCRYPTION_KEY_HEX", "KMS_MASTER_KEY", "..."],
    "canonical_map_sha256": "...",
    "critical_data_key_fingerprints": {
      "KMS_MASTER_KEY": "sha256:9f86d081884c...",
      "OBJECT_STORAGE_KEK_KEYRING": "sha256:4b227777d4dd...",
      "BACKUP_ENCRYPTION_KEY_HEX": "sha256:ef2d127de37b..."
    }
  },
  "files": [
    {
      "path": "source/deploy.env",
      "mode": "0600",
      "size_bytes": 3842,
      "sha256": "..."
    }
  ]
}
```

### 4.4 Client-Side Passphrase Encryption (`age::scrypt`)

- Use `age` (`0.11.x`, already in `backend-rs/Cargo.lock` with `scrypt` built in) + `secrecy::SecretString` + `zeroize::Zeroizing<Vec<u8>>`:
  - **Encrypt:**
    ```rust
    let mut recipient = age::scrypt::Recipient::new(SecretString::from(passphrase.to_owned()));
    recipient.set_work_factor(options.scrypt_work_factor); // default 18 (~200ms); 10 in unit tests
    let encryptor = age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))?;
    ```
    Write binary (non-armored) `age` ciphertext directly to `<stem>.tar.zst.age` via `util::write_atomic(path, &ciphertext, 0o600)`.
  - **Decrypt:**
    ```rust
    let mut identity = age::scrypt::Identity::new(SecretString::from(passphrase.to_owned()));
    identity.set_max_work_factor(22);
    ```
- **Identical Artifact Rule:** `pgctl` encrypts **once** in memory/temp file, writes `<local_dir>/<bundle_id>.tar.zst.age` (`0600`), computes `bundle_sha256 = sha256(&ciphertext)`, and uploads that **exact byte slice** to Google Drive. Local copy and Google Drive copy are bit-for-bit identical.

---

## 5. Native Google Drive API v3 Integration (`pgctl/src/state_backup/gdrive.rs`)

### 5.1 Workspace Dependencies (`backend-rs/bins/pgctl/Cargo.toml`)

Add existing workspace crates only (zero new external dependencies in `backend-rs/Cargo.toml`):

```toml
reqwest.workspace = true
rustls.workspace = true
jsonwebtoken.workspace = true
secrecy.workspace = true
zeroize.workspace = true
chrono.workspace = true
hex.workspace = true
url.workspace = true
```

*(Note: when constructing `reqwest::Client`, install or pass the `rustls::crypto::ring::default_provider()` explicitly because workspace `reqwest` uses `rustls-no-provider`.)*

### 5.2 Authentication Flows

1. **Service Account JSON (`GdriveAuthMode::ServiceAccount` or `Auto`):**
   - Load JSON from `service_account_json_path` (enforcing mode `0600` on Unix via `SecretStore`-style permission check — refuse group/world-readable service account keys!) or from `secret:deploy_state_gdrive_service_account_json`.
   - Validate `"type": "service_account"`, non-empty `client_email`, `private_key` (PEM PKCS#8), and `token_uri` (default `https://oauth2.googleapis.com/token`, overridden by `endpoint_override` in tests).
   - Mint a 5-minute RS256 JWT (`jsonwebtoken::Algorithm::RS256`) with claims:
     - `iss`: `client_email`
     - `scope`: `"https://www.googleapis.com/auth/drive"` (required when writing to a folder shared with the Service Account by a user or in a Shared Drive)
     - `aud`: `token_uri`
     - `iat`: `now_unix`, `exp`: `now_unix + 300`
   - `POST {token_uri}` (`application/x-www-form-urlencoded`: `grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion=<jwt>`).
   - Store `access_token` in `Zeroizing<String>`.
   - **Personal-Drive Service Account Quota Diagnostic:** If upload returns HTTP `403` with reason `storageQuotaExceeded`, map it to an explicit remediation message:
     > `"Google Drive rejected the Service Account upload with storageQuotaExceeded (service accounts have 0 GB quota on personal Gmail Drives). Either place the folder inside a Google Workspace Shared Drive, or switch to personal OAuth 2.0 via 'pgctl state gdrive-auth --env <path>'."`

2. **OAuth 2.0 Refresh Token (`GdriveAuthMode::OauthRefreshToken` or `Auto`):**
   - Read `oauth_client_id`, `secret:deploy_state_gdrive_oauth_client_secret`, and `secret:deploy_state_gdrive_oauth_refresh_token`.
   - `POST {oauth_base}/token` (`grant_type=refresh_token`, `client_id`, `client_secret`, `refresh_token`) -> `Zeroizing<String>` `access_token`.
   - If Google returns `invalid_grant` (revoked/expired testing refresh token), fail closed with remediation pointing to `pgctl state gdrive-auth --env <path>`.

3. **Interactive One-Time Setup Helper (`pgctl state gdrive-auth`):**
   - Accepts `--env <PATH>` (or `--store <PATH>`), `--client-id <ID>` (or prompts), reads `client_secret` via hidden TTY / stdin, and optional `--create-folder <NAME>` (default `"pgctl-state-backups"`).
   - Binds an ephemeral loopback listener `127.0.0.1:0` (`tokio::net::TcpListener`), generates a 32-byte CSPRNG `state` + S256 PKCE `code_verifier`/`code_challenge`.
   - Scope selection:
     - When `--create-folder` is used (default), requests narrow least-privilege scope `https://www.googleapis.com/auth/drive.file` (the app only ever sees the backup folder and files it created!).
     - When `--existing-folder-id <ID>` is passed, requests `https://www.googleapis.com/auth/drive` so the app can access a pre-existing user-created folder.
   - Prints the authorization URL (`access_type=offline`, `prompt=consent`), awaits the loopback redirect `/callback?code=...&state=...` (timeout 300 s), exchanges `code` + `code_verifier` for `refresh_token`, optionally creates the Drive folder (`mimeType = application/vnd.google-apps.folder`) and captures `folder_id`, and atomically updates `DEPLOY_STATE_GDRIVE_*` in the `0600` `.env` file without echoing secrets to stdout!

### 5.3 Drive API v3 Operations (`supportsAllDrives=true` Everywhere)

Every Drive v3 request passes `supportsAllDrives=true` (and `includeItemsFromAllDrives=true` on `files.list`) so personal folders and Google Workspace Shared Drives behave identically:

1. **`verify_folder(&self, folder_id: &str)` (Stage 2 Preflight & `pgctl state`):**
   - `GET {api_base}/drive/v3/files/{folder_id}?supportsAllDrives=true&fields=id,name,mimeType,trashed,capabilities(canAddChildren)`
   - Assert `mimeType == "application/vnd.google-apps.folder"`, `trashed == false`, and `capabilities.canAddChildren == true`.

2. **`upload_bundle(&self, req: &UploadBundleRequest) -> Result<DriveFileReceipt, GdriveError>`:**
   - `POST {api_base}/upload/drive/v3/files?uploadType=multipart&supportsAllDrives=true&fields=id,name,size,md5Checksum,sha256Checksum,createdTime,appProperties`
   - Multipart `related` body:
     - Part 1 (`application/json; charset=UTF-8`):
       ```json
       {
         "name": "pg-prod-production-20261214T143514Z-76f03d58.tar.zst.age",
         "parents": ["<folder_id>"],
         "mimeType": "application/octet-stream",
         "description": "pgctl encrypted deployment state bundle (age/scrypt)",
         "appProperties": {
           "pgctl_bundle": "1",
           "format_version": "1",
           "deploy_name": "pg-prod",
           "environment": "production",
           "git_commit": "76f03d58",
           "ca_sha256_12": "a1b2c3d4e5f6",
           "state_fp_12": "9f8e7d6c5b4a"
         }
       }
       ```
       *(Note: Google Drive caps each `appProperties` key+value UTF-8 byte sum at 124 bytes; keep keys/values short as shown above!)*
     - Part 2 (`application/octet-stream`): raw `.tar.zst.age` ciphertext bytes.
   - Verify returned `size == ciphertext.len()` and, when `sha256Checksum` is present, `sha256Checksum.eq_ignore_ascii_case(&expected_sha256)`.

3. **`download_bundle(&self, file_id: &str) -> Result<Vec<u8>, GdriveError>`:**
   - `GET {api_base}/drive/v3/files/{file_id}?alt=media&supportsAllDrives=true`
   - Enforce a hard upper size bound (`64 MiB`) so a malformed response cannot exhaust control-host RAM.

4. **`list_bundles(&self, folder_id: &str, deploy_name: Option<&str>)`** & **`prune_old_bundles(...)`:**
   - Query `q`: `'{folder_id}' in parents and trashed = false and appProperties has { key='pgctl_bundle' and value='1' }` (plus `and appProperties has { key='deploy_name' and value='{deploy_name}' }` when scoped).
   - `orderBy=createdTime desc`, `pageSize=100`, `supportsAllDrives=true`, `includeItemsFromAllDrives=true`.
   - **Prune Safety Invariant:** Remote and local retention pruning **only** executes **after** the new bundle's Google Drive download + 8-point scratch restore drill has `PASSED`, and **never** deletes the newly drilled `file_id` or reduces count below `1`.

5. **Resilience & Redaction:**
   - Bounded retry (3 attempts, 500 ms → 1.5 s → 4 s exponential backoff) on connection reset, HTTP `429`, and `500/502/503/504`.
   - Register OAuth secrets and tokens with `pgctl::redact` and strip `Authorization` headers on all error paths.

---

## 6. Two-Leg Pre-Deployment Restore Drill & `pgctl up` Wiring

### 6.1 CLI Flags on `pgctl up` (`backend-rs/bins/pgctl/src/cli.rs`)

Add two explicit flags to `UpArgs`:

```rust
/// Break-glass (NON-PRODUCTION ONLY): skip the control-host local + Google Drive state backup
/// and bundle restore drill for an offline/throwaway development run. Hard-refused in production
/// even with `--i-know-what-i-am-doing`.
#[arg(long)]
pub skip_state_backup: bool,

/// Break-glass (NON-PRODUCTION ONLY): skip the pre-deploy live server `backup-daemon-rs`
/// scratch restore drill on `update` runs. Hard-refused in production.
#[arg(long)]
pub skip_pre_deploy_drill: bool,
```

Include `args.skip_state_backup` and `args.skip_pre_deploy_drill` in `orchestrate.rs::run_fingerprint`.

### 6.2 Production Hard-Refusal Gate (Stage 1 of `run_up`)

Immediately after `load_deployment_source` and problem checking (right beside the `--fast` production refusal at `orchestrate.rs:799-810`):

1. If `loaded.config.is_production()` and `(args.skip_state_backup || !loaded.config.state_backup.enabled)`:
   - Return `Report` with `exit: EXIT_PRECONDITION` (`3`):
     `"--skip-state-backup / DEPLOY_STATE_BACKUP_ENABLED=false is strictly forbidden for production environments; a verified local + Google Drive state backup and restore drill is mandatory before every production deploy"`
   - **Deliberately do not allow `--i-know-what-i-am-doing` to bypass this check.**
2. If `loaded.config.is_production()` and `args.skip_pre_deploy_drill`:
   - Return `Report` with `exit: EXIT_PRECONDITION` (`3`).

### 6.3 Stage 2 Preflight Extension (`backend-rs/bins/pgctl/src/preflight.rs`)

In `evaluate_preflight` (and `fast_deploy::fast_preflight` when state fingerprint changed):
- When `loaded.config.state_backup.enabled && !skip_state_backup`:
  1. **Local Backup Dir Check (`STATE_BACKUP_LOCAL_DIR_UNWRITABLE`):** Resolve `local_dir`, verify parent can be created/written with mode `0700`, and verify `>= 64 MiB` free disk space.
  2. **Service Account File Mode Check (`STATE_BACKUP_SA_INSECURE_PERMISSIONS`):** When `service_account_json_path` is used, verify file exists and Unix mode has `mode & 0o077 == 0`.
  3. **Live Google Drive Reachability Check (`STATE_BACKUP_GDRIVE_UNREACHABLE` / `STATE_BACKUP_GDRIVE_FOLDER_INVALID`):** When `probe_hosts` (`!args.offline`), exchange OAuth token and call `gdrive.verify_folder(&folder_id)` with a 15 s timeout. Any failure emits a `PreflightSeverity::Error` finding in phase `"P3"` so `pgctl preflight` and `pgctl up` stop in `< 2 seconds` before compiling Rust or portals.

### 6.4 Stage 6b: Control-Host State Backup & 8-Point Round-Trip Restore Drill

Placed in `orchestrate.rs` right after Stage 6 (`release package`) and **before** Stage 7 (`bootstrap & firewall`):

- **Why after Stage 5 & Stage 6 (and still before any remote host mutation)?**
  Stage 2 (`preflight`) has already updated/verified `known_hosts` and checked remote CA identity; Stage 5 (`internal PKI`) has already generated or rotated `pki/internal-ca.key`, `intermediate-ca.key`, and all topology leaves locally; Stage 6 has computed `release_id` and `commit`. Zero SSH write commands have touched any server yet. Backing up here guarantees that **even on a brand-new first-time production install (`fresh`) or a `--rotate-certs` recovery run**, the newly minted CA private key is safely backed up locally, uploaded to Google Drive, and proven restorable **before** any target host installs a single certificate!

- **`--fast` Receipt Reuse (Non-Production Only):**
  Compute `state_fingerprint_sha256` over:
  - `loaded.source_sha256` (or SHA-256 of `pgctl.toml`),
  - canonical `BTreeMap` SHA-256 of `loaded.secrets`,
  - sorted `(relative_filename, sha256)` of every file in `pki_dir`,
  - SHA-256 of `known_hosts` (if present).
  If `args.fast` is true (already guaranteed non-production) and `.pgctl-state/<name>/last-state-backup-receipt.json` has:
  - `drill_passed == true`,
  - `state_fingerprint_sha256 == current_fingerprint`,
  - `!gdrive_file_id.is_empty()`,
  - `Path::new(&receipt.local_bundle_path)` exists with mode `0600` and on-disk SHA-256 `== receipt.bundle_sha256`,
  - `now_unix.saturating_sub(receipt.drilled_at_unix) <= u64::from(config.state_backup.fast_reuse_max_age_hours) * 3600`,
  then log `[6b/16] state backup receipt valid & unchanged (fast reuse: gdrive=<file_id>)` and proceed! Otherwise execute the full backup + upload + drill.

- **`--dry-run` Behavior:**
  Build and encrypt the `.tar.zst.age` bundle in an ephemeral temp dir and run the full decryption + 8-point validation drill locally (without uploading to or pruning Google Drive, honoring `--dry-run`'s zero-external-mutation contract), then exit cleanly at the existing dry-run boundary.

- **Full Execution & 8-Point Round-Trip Restore Drill Checklist (Normal & Production Runs):**
  1. **Package & Encrypt:** Build deterministic `.tar.zst` in temp staging, encrypt once via `age::scrypt` using `DEPLOY_STATE_BACKUP_PASSPHRASE`, atomically write `<local_dir>/<bundle_id>.tar.zst.age` (`0600`), compute `bundle_sha256`.
  2. **Google Drive Upload:** Call `gdrive.upload_bundle(...)` and assert Drive's returned byte size (and checksum) equals `ciphertext.len()` / `bundle_sha256`.
  3. **Round-Trip Download (Check 1 & 2):** Call `gdrive.download_bundle(&upload.file_id)` into memory/temp file inside a fresh `0700` `tempfile::Builder::new().prefix("pgctl-state-drill-").tempdir()` — **never reading the local `.tar.zst.age` copy** — and assert `sha256(&downloaded_bytes) == bundle_sha256`.
  4. **Passphrase Decryption & Safe Unpack (Check 3):** Decrypt `downloaded_bytes` with `age::scrypt::Identity` using `DEPLOY_STATE_BACKUP_PASSPHRASE` and unpack into `drill_dir.path()`. Reject any tar entry with `..`, leading `/`, symlink, hardlink, device node, or unexpected path prefix.
  5. **Manifest Integrity & File Modes (Check 4):** Parse `drill_dir/bundle-manifest.json`; verify every file in `manifest.files` exists on disk with exact `size_bytes`, `sha256`, and Unix mode (`0600` for secret/key files), and verify no unlisted files exist.
  6. **Config & Hydrated `.env` Validation (Check 5):** Load both `drill_dir/source/<source_file>` and `drill_dir/source/deploy.hydrated.env` through `compile_env` / `parse_toml` + `validate` + `validate_secrets`; assert zero `Severity::Error` findings and `AUTO_GENERATE_MISSING_SECRETS=false` in `deploy.hydrated.env`.
  7. **`AgeStore` Cryptographic Round-Trip (Check 6):** Instantiate `AgeStore` pointing at `drill_dir/pgctl-state/{secrets.age, secrets.agekey, secrets.agepub}`, call `decrypt_map()`, and assert the decrypted `SecretMap` equals `loaded.secrets` key-for-key and value-for-value.
  8. **Critical Data-Key & Internal PKI Verification (Check 7 & 8):**
     - Assert byte-for-byte equality of `KMS_MASTER_KEY`, `KMS_MASTER_KEY_HEX`, `KMS_KEYS_JSON` (when configured), `OBJECT_STORAGE_KEK_KEYRING` (when object storage enabled), `BACKUP_ENCRYPTION_KEY_HEX` (when backup enabled), and `SESSION_SIGNING_ED25519_SEED` (when session signing v2 enabled).
     - Run `pgctl::pki::verify` against `drill_dir/pki` and the restored `PgctlConfig` (`within_days = 0`), verifying `internal-ca.key` matches `internal-ca.crt`, `intermediate-ca.key` matches `intermediate-ca.crt` and chains to `internal-ca.crt`, `crl.pem` verifies, and every topology leaf certificate + private key exists with valid SANs and `0600` key permissions.
  9. **Receipt & Retention:** Persist `<local_dir>/<bundle_id>.receipt.json` (`0600`) and `.pgctl-state/<name>/last-state-backup-receipt.json` (`0600`), zeroize secret buffers, drop `drill_dir`, and prune local/Drive bundles exceeding `local_retention_count` / `gdrive.retention_count`.

### 6.5 Stage 6c: Pre-Deploy Live Server Platform Backup & Scratch Restore Drill (`update` Mode)

When `mode_plan.fleet_mode == ResolvedDeployMode::Update`, `loaded.config.services.backup.enabled`, `loaded.config.state_backup.require_server_drill_on_update`, `!args.fast`, and `!args.skip_pre_deploy_drill`:

1. Extract the existing Stage 12 mTLS backup-daemon curl/client logic (`orchestrate.rs:2496-2631`) into a reusable module `backend-rs/bins/pgctl/src/state_backup/server_drill.rs` supporting both `trigger_full_backup` and `trigger_and_poll_restore_drill`.
2. **Pre-Mutation Execution (Stage 6c — before Stage 7 touches any host):**
   - Connect to `backup_host` via SSH.
   - Probe `systemctl is-active pg-backup-daemon` and `GET /health` over mTLS (`backup-client` leaf).
   - **Case A (`pg-backup-daemon` is active — normal production/dev update):**
     1. `POST /v1/backups/trigger` (`Idempotency-Key: pre-deploy-backup-<release_id>-<epoch>`, body `{"target":"all","kind":"full","requestedBy":"pgctl-pre-deploy"}`) -> poll `GET /v1/runs?limit=50` up to `1800s` until `status == "PASSED"`.
     2. `POST /v1/drills/run` (`Idempotency-Key: pre-deploy-drill-<release_id>-<epoch>`, body `{"latest":true,"requestedBy":"pgctl-pre-deploy"}`) -> poll `GET /v1/drills?limit=25` up to `1800s` until `status == "PASSED"`.
     3. Parse the drill report row and assert:
        - `status == "PASSED"`,
        - `doubleEntryDrift` parses to zero (`"0"` / `"0.0000"`),
        - `balanceMismatches == 0`,
        - `auditBrokenLinks == 0`,
        - every check in `checks` (including `object_storage` parity & KEK sample decryption when `services.object_storage.enabled`) passed.
     4. Record `pre_deploy_backup_passed = true` for this `run_up` invocation.
     5. If either the backup or the scratch restore drill fails or times out, **abort immediately with `EXIT_PRECONDITION` (`3`)** before Stage 7 mutates any package, storage config, migration, or binary!
   - **Case B (`pg-backup-daemon` is not yet installed on an older host upgrading into backup-daemon):**
     - If `loaded.config.is_production()` and `/var/lib/pgctl/deploy-state.json` already had `services.backup` enabled previously (i.e. the daemon crashed or is unhealthy), **fail closed immediately** (`PRE_DEPLOY_BACKUP_DAEMON_UNHEALTHY`).
     - If the backup role is newly added on this first convergence, defer Leg B to **Stage 12** (immediately after Stage 9 installs/starts `pg-backup-daemon` and **before** `core-rs migrate deploy` runs), where both the full backup **and** the restore drill must pass before migrations execute.
3. **Stage 12 Deduplication:**
   - In Stage 12 (`orchestrate.rs:2496`), if `pre_deploy_backup_passed` is already `true` and Stage 8 (`storage provision`) made `0` restart/config changes to PostgreSQL/Redis/Object-Storage, skip triggering a redundant second full backup before `core-rs migrate deploy` (logging `pre-migration backup & restore drill already verified in Stage 6c (<job_id>, <drill_id>)`). If Stage 8 *did* converge storage settings, Stage 12 triggers a fresh pre-migration backup as before.

---

## 7. Anti-Bypass Missing-Input Contract & AI Agent Governance ("Ask, Never Over-Pass")

When an AI coding agent (OpenCode, Claude Code, Antigravity/Gemini, Cursor, Codex, etc.) runs a deployment and hits a missing credential — such as a missing `sudo` password, missing Google Drive OAuth/Service-Account credentials, missing `DEPLOY_STATE_BACKUP_PASSPHRASE`, missing SSH private key, or missing `pki/` CA — a naive agent will often try to "fix" the failure by flipping `DEPLOY_STATE_BACKUP_ENABLED=false`, setting `AUTO_GENERATE_MISSING_SECRETS=true`, inventing a dummy passphrase, or appending `--skip-state-backup`, `--skip-preflight`, `--skip-firewall`, `--rotate-certs`, or `--only=...`.

This plan prevents bypasses at **two independent layers**: technical enforcement inside `pgctl` and normative rules across the repository's AI agent instruction files.

### 7.1 Engine-Level `[INPUT_REQUIRED]` Diagnostics & Agent-Session Bypass Lock (`pgctl`)

1. **Agent-Session Detection (`pgctl/src/agent_guard.rs`):**
   Implement `pub fn is_agent_session() -> bool`, returning `true` when any recognized coding-agent environment variable is non-empty:
   `OPENCODE`, `OPENCODE_AGENT`, `CLAUDECODE`, `CLAUDE_CODE`, `ANTIGRAVITY_CLI`, `ANTIGRAVITY_AGENT`, `GEMINI_CLI`, `CURSOR_AGENT`, `CURSOR_TRACE_ID`, `CODEX_CI`, `CODEX_SANDBOX`, `AIDER`, `WINDSURF_AGENT`, or `PGCTL_AGENT_MODE=1`.

2. **Technical Lock on Bypass & Destructive Workaround Flags (`AGENT_BYPASS_FORBIDDEN`):**
   When `is_agent_session()` is `true`, `pgctl up` **hard-refuses** (`exit: EXIT_PRECONDITION = 3`) all workaround/bypass flags unless `--human-approved-override <EXPLICIT_USER_REASON>` is also supplied (and in `production`, `--skip-state-backup`, `--skip-pre-deploy-drill`, `DEPLOY_STATE_BACKUP_ENABLED=false`, and `AUTO_GENERATE_MISSING_SECRETS=true` remain unconditionally refused even *with* `--human-approved-override` or `--i-know-what-i-am-doing`):
   - `--skip-state-backup`
   - `--skip-pre-deploy-drill`
   - `--skip-preflight`
   - `--skip-firewall`
   - `--skip-verify`
   - `--allow-migration-without-backup`
   - `--rotate-certs`
   - `--accept-new-host-keys`
   - `--force-fresh`

   Also guard against `.env` tampering during an agent session: when `is_agent_session()` is `true` and `DEPLOY_STATE_BACKUP_ENABLED=false` is set in `.env` without `PGCTL_HUMAN_APPROVED_SKIP_STATE_BACKUP=1`, `pgctl up` stops with `[INPUT_REQUIRED] AGENT_ENV_BYPASS_BLOCKED` telling the agent to ask the user either for Google Drive credentials or for explicit user confirmation.

3. **Interactive TTY Prompt vs Non-Interactive `[INPUT_REQUIRED]` Abort:**
   - **Interactive Human Terminal (`stdin.is_terminal() && stderr.is_terminal() && !args.yes && !is_agent_session()`):**
     - Missing sudo password when remote `sudo -n true` fails → prompts on `/dev/tty` with echo disabled (`Enter sudo password for <user>@<host>:`), storing it only in `Zeroizing<String>` in RAM.
     - Missing `DEPLOY_STATE_BACKUP_PASSPHRASE` → prompts on `/dev/tty` with echo disabled (twice to confirm when creating a new backup), offering to persist it to the `0600` secret store.
     - Missing `DEPLOY_STATE_GDRIVE_*` → prompts to launch `pgctl state gdrive-auth --env <path>` interactively or enter Service Account path + Folder ID.
   - **AI Agent or Non-TTY Run (`is_agent_session() || !stdin.is_terminal() || args.yes`):**
     - **Never hangs waiting on stdin/TTY, never skips the check, and never synthesizes a fallback.**
     - Exits immediately with `EXIT_PRECONDITION` (`3`) before any mutation and emits a standardized `stderr` directive designed to halt LLM workaround loops:
       ```text
       [INPUT_REQUIRED] <CODE> (<field_or_host>): <precise explanation of what is missing>
       ACTION_FOR_AGENT: STOP IMMEDIATELY. Do NOT pass --skip-*, --rotate-certs, --accept-new-host-keys, --allow-migration-without-backup, or --only, do NOT set DEPLOY_STATE_BACKUP_ENABLED=false or AUTO_GENERATE_MISSING_SECRETS=true, and do NOT invent placeholder secrets. Ask the user to provide or configure <exact input> before retrying.
       ```

4. **Complete Missing-Input Matrix Covered by `[INPUT_REQUIRED]`:**

   | Missing / Failing Prerequisite | Problem / Preflight Code | Exact `ACTION_FOR_AGENT` Prompt Requirement |
   | :--- | :--- | :--- |
   | Remote `sudo -n true` requires a password & `DEPLOY_SUDO_PASSWORD` / `PGCTL_SUDO_PASSWORD` unset | `SUDO_PASSWORD_REQUIRED` (upgrades `SUDO_FAILED` when password was empty) | Ask the user to set `DEPLOY_SUDO_PASSWORD` in `0600` `deploy.env` (or `pgctl secrets set DEPLOY_SUDO_PASSWORD` / NOPASSWD sudo). |
   | `DEPLOY_STATE_GDRIVE_FOLDER_ID` or OAuth / Service Account credentials missing or expired | `STATE_BACKUP_GDRIVE_FOLDER_REQUIRED` / `STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE` / `STATE_BACKUP_GDRIVE_AUTH_EXPIRED` | Ask the user for their Google Drive Folder ID + Service Account JSON path, or ask them to run `pgctl state gdrive-auth --env <path>` once in their terminal. |
   | Plain Google Cloud API key (`AIza...`) supplied instead of OAuth 2.0 / Service Account | `STATE_BACKUP_GDRIVE_PUBLIC_API_KEY_UNSUPPORTED` | Explain that Google Drive uploads require OAuth 2.0 or a Service Account JSON key (not a public `AIza...` key) and ask the user which one to configure. |
   | `DEPLOY_STATE_BACKUP_PASSPHRASE` missing or too weak | `STATE_BACKUP_PASSPHRASE_REQUIRED` / `STATE_BACKUP_PASSPHRASE_WEAK` | Ask the user to set a strong memorable passphrase (`>= 16` chars) in `DEPLOY_STATE_BACKUP_PASSPHRASE` inside `0600` `deploy.env`; never invent one for them. |
   | `DEPLOY_SSH_KEY_PATH` / `*_SSH_KEY_PATH` file missing or passphrase-locked without agent | `SSH_KEY_REQUIRED` | Ask the user for the valid SSH private key path on this machine (or to load their encrypted key via `ssh-add`). |
   | Target host key absent from `known_hosts` under `strict` policy | `KNOWN_HOSTS_UNPINNED` | Ask the user to verify the host fingerprint and run `pgctl hosts enrol` (or restore `known_hosts` via `pgctl state restore`). |
   | Target has an existing CA, local `pki/` is missing or mismatched | `PKI_LOCAL_MISSING` / `PKI_TARGET_MISMATCH` | Ask the user to restore the deployment bundle (`pgctl state restore --from-gdrive`) — **never** run `--rotate-certs` unless the user confirms the old CA is permanently lost and approves a rotation window. |
   | Required secret or production data key (`KMS_MASTER_KEY`, `OBJECT_STORAGE_KEK_KEYRING`, `BACKUP_ENCRYPTION_KEY_HEX`, DB/Redis passwords) missing | `PRODUCTION_DATA_KEY_REQUIRED` / `SECRET_MISSING` | Ask the user to populate the real secret values in `0600` `deploy.env` or `secrets.age` — **never** enable `AUTO_GENERATE_MISSING_SECRETS` or use dummy secrets. |

### 7.2 Mandatory Repository Agent Governance Updates (`AGENTS.md` & `.opencode/**`)

As part of implementation, update `AGENTS.md`, `.opencode/quick-mode.md`, and `.opencode/agents/quick.md` (which `CLAUDE.md`, `GEMINI.md`, `.github/copilot-instructions.md`, `.cursor/rules/project-design.mdc`, and `.windsurfrules` all delegate to) with the following normative rule:

1. **Add to `AGENTS.md` (new section `## Deployment Safety & Missing-Input Policy (STRICT — ZERO BYPASSES)` and referenced in `Operating modes`):**
   ```markdown
   ## Deployment Safety & Missing-Input Policy (STRICT — ZERO BYPASSES)

   1. **Never Bypass Missing Prerequisites:** When running or preparing a deployment (`deploy/deploy.sh`, `pgctl up`, `pgctl provision`, `pgctl deploy`) in **any** environment (`development`, `test`, `staging`, or `production`), if any required input or preflight check is missing or fails — including `DEPLOY_SUDO_PASSWORD` / `PGCTL_SUDO_PASSWORD`, Google Drive credentials or folder ID (`DEPLOY_STATE_GDRIVE_*`), `DEPLOY_STATE_BACKUP_PASSPHRASE`, `DEPLOY_SSH_KEY_PATH`, `known_hosts`, local `pki/` (`PKI_LOCAL_MISSING` / `PKI_TARGET_MISMATCH`), or any required secret/data key — **STOP immediately and ask the user to provide or configure it**.
   2. **Forbidden Workarounds ("Never Over-Pass"):** An agent must **never** work around a missing credential or failed safety gate by:
      - editing `.env` or `pgctl.toml` to set `DEPLOY_STATE_BACKUP_ENABLED=false`, `DEPLOY_STATE_REQUIRE_SERVER_DRILL=false`, `FIREWALL_ENABLED=false`, or `AUTO_GENERATE_MISSING_SECRETS=true` (`AUTO_GENERATE_MISSING_SECRETS=true` is hard-forbidden in `production` at all times);
      - passing `--skip-state-backup`, `--skip-pre-deploy-drill`, `--skip-preflight`, `--skip-firewall`, `--skip-verify`, `--allow-migration-without-backup`, `--rotate-certs`, `--accept-new-host-keys`, `--force-fresh`, or `--only=...` without the user's explicit prior instruction for that exact flag;
      - inventing placeholder/random passphrases (`DEPLOY_STATE_BACKUP_PASSPHRASE`) or dummy secrets on the user's behalf.
   3. **Safe Credential Collection:** Prefer asking the user to write sensitive values directly into the untracked `0600` `.env` / `pgctl secrets set <NAME>` / `pgctl state gdrive-auth --env <path>` in their terminal (so secrets stay out of chat logs), or write user-supplied values only to the `0600` untracked `.env` without echoing them.
   ```

2. **Add matching bullet to `.opencode/quick-mode.md` (`### Production guardrail` -> `### Deployment safety & missing-input guardrail`) and `.opencode/agents/quick.md` (`Rules`):**
   - Explicitly remind the Quick Change agent that even in `/quick` mode and even on `development` targets with `--fast`, missing sudo passwords, Google Drive credentials, state-backup passphrases, SSH keys, or PKI CAs must **always** pause and ask the user — never bypass with `--skip-*` or `.env` edits.

---

## 8. Operator & Disaster-Recovery CLI (`pgctl state …`)

Add `Command::State(StateArgs)` (`#[command(subcommand)] pub command: StateCommand`) to `backend-rs/bins/pgctl/src/cli.rs`, routed in `commands.rs` to a new `backend-rs/bins/pgctl/src/commands_state.rs`:

| Command | Purpose & Flags |
| :--- | :--- |
| `pgctl state gdrive-auth` | `--env <PATH>` \| `--out-env <PATH>`, `--client-id <ID>`, `--create-folder <NAME>` (default `"pgctl-state-backups"`), `--existing-folder-id <ID>`. Runs loopback OAuth 2.0 + PKCE flow, verifies folder write capability, and writes `DEPLOY_STATE_GDRIVE_*` atomically (`0600`). |
| `pgctl state backup` | `[--file <PATH>] [--secrets <PATH>] [--local-only]`. Creates the encrypted `.tar.zst.age` bundle locally, uploads to Google Drive (`--local-only` refused in `production`), runs the full 8-point round-trip restore drill, writes receipt, and prunes old archives. Supports `--json`. |
| `pgctl state drill` | `[--file <PATH>] [--gdrive-file-id <ID> \| --bundle <LOCAL_PATH>] [--passphrase-stdin]`. Downloads the latest (or specified) bundle from Google Drive into a `0700` temp scratch dir, runs all 8 verification checks without touching live control-host files, prints a structured report, and destroys scratch. |
| `pgctl state list` | `[--file <PATH> \| --folder-id <ID>] [--deploy-name <NAME>] [--limit <N>] [--json]`. Lists local and Google Drive bundles with `bundle_id`, `created_at`, `environment`, `git_commit`, `ca_sha256_12`, `size_bytes`, and `gdrive_file_id`. |
| `pgctl state restore` | `(--from-gdrive [--file-id <ID> \| --latest --deploy-name <NAME> --folder-id <ID>] \| --bundle <LOCAL_PATH>) --out-dir <DIR> [--passphrase-stdin] [--use-hydrated-env] [--force]`. **Bare-metal control-host disaster recovery.** Prompts for passphrase on `/dev/tty` (or reads `PGCTL_STATE_BACKUP_PASSPHRASE` / `--passphrase-stdin`; **never** accepts `--passphrase <VAL>` in `argv`), downloads/reads `.tar.zst.age`, runs the 8-point integrity & PKI verification first, refuses to overwrite non-empty files without `--force`, atomically materializes `deploy.env` (`0600`), `pki/` (`0700` dir, `0600` keys), `.pgctl-state/<name>/` (`0700`), and `known_hosts` (`0600`), and prints the exact safe next command (`./deploy/deploy.sh <out-dir>/deploy.env --update --dry-run --verbose`). |

**Bare-Metal Recovery UX Note (`pgctl state restore` when `deploy.env` is lost):**
On a brand-new laptop where `deploy.env` does not exist yet, `pgctl state restore --from-gdrive` cannot read Google Drive credentials from `deploy.env`! Therefore `pgctl state restore` must accept Google Drive credentials directly via:
- `--service-account-path <PATH>` (or `PGCTL_GDRIVE_SERVICE_ACCOUNT_PATH`), **or**
- running `pgctl state gdrive-auth --out-creds ~/.config/pgctl/gdrive-recovery.env` + `--gdrive-creds ~/.config/pgctl/gdrive-recovery.env`, **or**
- manually downloading `<bundle>.tar.zst.age` from the Google Drive web UI in a browser and running `pgctl state restore --bundle ~/Downloads/<bundle>.tar.zst.age --out-dir ./deploy/recovered` (which needs **only** the memorable passphrase and zero API setup during an emergency!).
Supporting browser-downloaded `--bundle` alongside `--from-gdrive` means an operator can recover in 30 seconds even before setting up OAuth CLI credentials on the new machine.

---

## 9. CI Workflow, Launcher & Local Dev Wiring

1. **`.github/workflows/fresh.yml`:**
   - Document optional repository secrets `DEPLOY_STATE_BACKUP_PASSPHRASE` and `DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_JSON` (or include `DEPLOY_STATE_BACKUP_*` / `DEPLOY_STATE_GDRIVE_*` directly inside the `DEPLOY_ENV` secret!).
   - Crucial safety improvement for ephemeral runners: when `inputs.rotate_certs == true` (or on the first fresh install where `DEPLOY_PKI_TAR` was empty), Stage 6b automatically backs up and drills the newly minted/rotated `pki/` to Google Drive **before** Stage 7 deploys it to the server — preventing an ephemeral GitHub Actions runner from destroying the only copy of a newly rotated CA when the job cleans up!
   - When `DEPLOY_PKI_TAR` is unset on an ephemeral runner but Google Drive state backup credentials are present in `DEPLOY_ENV`, add an optional step (`pgctl state restore --from-gdrive --latest ...` or workflow input `restore_state_from_gdrive: true`) to hydrate `deploy/pki` and `known_hosts` directly from the latest verified Google Drive state bundle.

2. **`deploy/deploy.sh` & `scripts/pki-export-secret.sh`:**
   - Keep `deploy/deploy.sh` `0600` check unchanged; add a deprecation/cross-reference comment in `scripts/pki-export-secret.sh` pointing operators to `pgctl state backup` / `pgctl state restore` as the comprehensive replacement for PKI-only tar exports.

3. **`scripts/deploy-localhost.sh` & `pgctl local up`:**
   - `pgctl local up` supervises local loopback binaries for code/UI testing without SSH provisioning; keep `pgctl local up` unaffected so unit/Playwright harnesses need no Google Drive network access.
   - Full `.env` deployments via `./deploy/deploy.sh` (`pgctl up`) enforce `DEPLOY_STATE_BACKUP_ENABLED=true` by default in `development` as well as `staging` and `production`, with `--fast` reusing verified 24 h receipts when state is unchanged and `--skip-state-backup` available as an explicit non-production-only flag.

---

## 10. Phased Implementation Plan (For Implementing Agent)

Execute in seven self-contained phases; keep every phase compiling cleanly.

### Phase SB-1 — Config Model, Secret Registry, Importer & Production `AUTO_GENERATE_MISSING_SECRETS` Ban (`pg-deploy-config`)
- **Files:**
  - `backend-rs/crates/pg-deploy-config/src/model.rs` (`StateBackupConfig`, `GdriveBackupConfig`, `GdriveAuthMode`, `PgctlConfig.state_backup`)
  - `backend-rs/crates/pg-deploy-config/src/secrets_registry.rs` (4 new `SecretId` variants)
  - `backend-rs/crates/pg-deploy-config/src/problem.rs` (new `codes::*` constants including `PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS`)
  - `backend-rs/crates/pg-deploy-config/src/validate.rs` (production `AUTO_GENERATE_MISSING_SECRETS=true` hard error, production data-key presence checks, passphrase entropy error check, Google Drive config & `AIza...` public API key rejection)
  - `backend-rs/crates/pg-deploy-config/src/import_env.rs` (`compile_env` skips secret generation when `config.is_production()` and **never** auto-generates `DEPLOY_STATE_BACKUP_PASSPHRASE` or `DEPLOY_STATE_GDRIVE_*` in any environment; `ENV_KEY_MAP`, `import_state_backup`, `generate_env_template` for all 3 presets)
  - `backend-rs/bins/pgctl/src/config_load.rs` (`load_from_env` and `persist_generated_secrets` refuse `.pgctl-state/<name>/generated-secrets.env` when `environment == Production`)
  - `deploy/deploy.env.example` & `backend-rs/crates/pg-deploy-config/tests/fixtures/deploy.env.example`
- **Gate:** `cargo test -p pg-deploy-config` and `cargo test -p pgctl config_load` pass 100%, including JSON Schema generation (`pgctl config schema`) and explicit regression tests proving `DEPLOY_ENV=production` + `AUTO_GENERATE_MISSING_SECRETS=true` produces zero synthesized secrets and fails validation with `PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS`.

### Phase SB-2 — Bundle Packer, Hydrated `.env`, `age::scrypt` Crypto & 8-Point Local Drill (`pgctl`)
- **Files:**
  - `backend-rs/bins/pgctl/Cargo.toml` (enable workspace `reqwest`, `rustls`, `jsonwebtoken`, `secrecy`, `zeroize`, `chrono`, `hex`, `url`)
  - `backend-rs/bins/pgctl/src/state_backup/mod.rs`
  - `backend-rs/bins/pgctl/src/state_backup/bundle.rs` (deterministic tar+zstd staging, `deploy.hydrated.env` writer, `bundle-manifest.json`, `state_fingerprint_sha256`, `age::scrypt` seal/open, path-traversal-safe unpacker, `0600`/`0700` permission restorer)
  - `backend-rs/bins/pgctl/src/state_backup/drill.rs` (8-point verification runner returning structured `BundleDrillReport`, RAII zeroize + scratch wipe)
- **Gate:** Unit tests using `scrypt_work_factor = 10` cover round-trip seal/open, wrong passphrase failure, tampered ciphertext failure, tampered manifest SHA failure, missing `internal-ca.key` failure, mismatched `KMS_MASTER_KEY` failure, tar `../` path-traversal rejection, and `deploy.hydrated.env` secret materialization.

### Phase SB-3 — Native Google Drive API v3 Client & Hermetic Mock Drive Server (`pgctl`)
- **Files:**
  - `backend-rs/bins/pgctl/src/state_backup/gdrive.rs` (Service Account RS256 JWT exchange, OAuth2 refresh-token exchange, `verify_folder`, multipart `upload_bundle`, `download_bundle`, `list_bundles`, `prune_old_bundles`, `storageQuotaExceeded` diagnostic, retry/backoff, secret redaction)
  - `backend-rs/bins/pgctl/src/state_backup/gdrive_auth.rs` (loopback `127.0.0.1:0` PKCE OAuth helper + folder bootstrap)
- **Gate:** Unit & async integration tests spin up an in-process loopback `ntex` or `tokio::net::TcpListener` mock Google OAuth + Drive v3 server (`endpoint_override = "http://127.0.0.1:<port>"`) exercising Service Account JWT signature verification, OAuth refresh token flow, multipart upload, byte-exact `alt=media` download, corrupted-download detection during drill, `storageQuotaExceeded` handling, and post-drill retention pruning.

### Phase SB-4 — Pipeline Wiring, Agent Anti-Bypass Lock, Stage 6b/6c & `--fast` Receipt Reuse
- **Files:**
  - `backend-rs/bins/pgctl/src/agent_guard.rs` (`is_agent_session()`, `AGENT_BYPASS_FORBIDDEN` check on `--skip-*`/`--rotate-certs`/`--force-fresh`/`--accept-new-host-keys`/`--allow-migration-without-backup`, `[INPUT_REQUIRED]` + `ACTION_FOR_AGENT: STOP` formatter, and `/dev/tty` hidden-echo prompts for human TTY runs)
  - `backend-rs/bins/pgctl/src/cli.rs` (`UpArgs::{skip_state_backup, skip_pre_deploy_drill, human_approved_override}`)
  - `backend-rs/bins/pgctl/src/preflight.rs` (`SUDO_PASSWORD_REQUIRED` classification when password empty, `SSH_KEY_REQUIRED`, local backup dir + SA permissions + live Google Drive folder probe)
  - `backend-rs/bins/pgctl/src/state_backup/server_drill.rs` (reusable mTLS `backup-daemon-rs` `/v1/backups/trigger` + `/v1/drills/run` client & invariant assertions)
  - `backend-rs/bins/pgctl/src/orchestrate.rs` (production hard refusals, agent-session bypass refusal, Stage 6b bundle backup + Drive round-trip drill, Stage 6c pre-deploy server backup + restore drill, Stage 12 deduplication, `--fast` receipt fingerprint reuse, `--dry-run` local-only drill)
  - `backend-rs/bins/pgctl/src/redact.rs` (ensure passphrase, OAuth refresh token, client secret, Bearer token, and SA private key patterns are redacted)
- **Gate:** Orchestrator & preflight tests prove:
  1. Production deploy with `AUTO_GENERATE_MISSING_SECRETS=true`, without Google Drive/passphrase, or with `--skip-state-backup` / `--skip-pre-deploy-drill` fails at Stage 1 (`EXIT_PRECONDITION = 3`) **even when `--i-know-what-i-am-doing` and `--human-approved-override` are passed**.
  2. Development deploy (`environment = "development"`) requires state backup + Drive drill by default, never auto-generates `DEPLOY_STATE_BACKUP_PASSPHRASE`, succeeds against the mock Drive server, and writes identical bytes locally and remotely.
  3. Simulated corrupted download from Google Drive aborts at Stage 6b **before** Stage 7 connects to or mutates any target host.
  4. `pgctl up --fast` skips re-upload when `state_fingerprint_sha256` matches a `< 24h` receipt, and automatically re-uploads + drills as soon as a secret, `.env` line, PKI file, or `known_hosts` entry changes.
  5. When `OPENCODE=1` (or `CLAUDECODE=1` / `ANTIGRAVITY_AGENT=1` / `PGCTL_AGENT_MODE=1`) is set in the environment:
     - missing sudo password, missing Google Drive credentials, missing passphrase, or missing local PKI exits `3` with `[INPUT_REQUIRED]` and `ACTION_FOR_AGENT: STOP IMMEDIATELY`;
     - passing `--skip-state-backup`, `--skip-pre-deploy-drill`, `--skip-preflight`, `--skip-firewall`, `--rotate-certs`, `--accept-new-host-keys`, or `--allow-migration-without-backup` without `--human-approved-override` exits `3` with `AGENT_BYPASS_FORBIDDEN`.

### Phase SB-5 — `pgctl state` Disaster-Recovery CLI & End-to-End Bare-Metal Recovery Test
- **Files:**
  - `backend-rs/bins/pgctl/src/cli.rs` (`Command::State`, `StateCommand::{GdriveAuth, Backup, Drill, List, Restore}`)
  - `backend-rs/bins/pgctl/src/commands.rs` & `backend-rs/bins/pgctl/src/commands_state.rs`
- **Gate:** End-to-end disaster-recovery test:
  1. Initialize a full deployment dir (`deploy.env` with generated data keys, `pki/` with root + intermediate + topology leaves, `.pgctl-state/<name>/secrets.age`, `known_hosts`).
  2. Run `pgctl state backup` against the mock Google Drive server.
  3. Delete the entire local workspace (`rm -rf` simulated via `tempdir` drop — total control-host loss).
  4. On a blank directory, run `pgctl state restore --from-gdrive --latest --deploy-name <name> ... --out-dir <recovered>` (and separately test `--bundle <downloaded_file>`).
  5. Assert every restored file has `0600`/`0700` permissions, `pgctl pki verify` passes with zero warnings, `internal-ca.crt` SHA-256 is identical (zero CA rotation required!), and all data keys (`KMS_MASTER_KEY`, `OBJECT_STORAGE_KEK_KEYRING`, `BACKUP_ENCRYPTION_KEY_HEX`) match the original bytes.

### Phase SB-6 — Agent Governance Instructions (`AGENTS.md`, `.opencode/**`) & Regression Guard Test
- **Files:**
  - `AGENTS.md` (add `## Deployment Safety & Missing-Input Policy (STRICT — ZERO BYPASSES)` and reference in `Operating modes`)
  - `.opencode/quick-mode.md` & `.opencode/agents/quick.md` (add missing-input stop-and-ask rule & forbidden bypass flag list)
  - `tests/unit/deploy-launcher.test.ts` (add assertions that `AGENTS.md`, `.opencode/quick-mode.md`, and `.opencode/agents/quick.md` enforce the non-bypass / ask-user policy and `AUTO_GENERATE_MISSING_SECRETS=true` production ban)
- **Gate:** `cd tests && bunx vitest run unit/deploy-launcher.test.ts` passes.

### Phase SB-7 — CI Workflow, Launcher & Canonical `project-design/` Sync
- **Files:**
  - `.github/workflows/fresh.yml` & `tests/unit/fresh-deploy-workflow.test.ts`
  - `scripts/pki-export-secret.sh` (cross-reference note)
  - `project-design/parts/07-deploy/00-topology-and-config.md` (`[state_backup]`, new validation codes & CLI table)
  - `project-design/parts/07-deploy/02-pki.md` (PKI backup/recovery via `pgctl state`)
  - `project-design/parts/07-deploy/04-pipeline.md` (Stages 6b & 6c, `--fast` receipt reuse, workflow behavior)
  - `project-design/parts/07-deploy/06-backup-daemon.md` & `07-health-rollback-and-recovery.md` (pre-deploy drill contract & bare-metal control-host recovery runbook)
  - `project-design/parts/07-deploy/09-engine-audit-and-optimization.md` & `project-design/parts/09-future-and-unimplemented/03-deferred-features.md` (flip `D-22` from `missing` to `implemented`)
  - `design/README.md`, `project-design/appendices/design-source-map.md`, `project-design/TRACKER.md`
- **Final Verification Gate (`AGENTS.md`):**
  ```bash
  cd backend-rs && cargo fmt --all --check
  cd backend-rs && cargo clippy -p pg-deploy-config -p pg-deploy-plan -p pgctl -p backup-daemon-rs --all-targets -- -D warnings
  cd backend-rs && cargo test -p pg-deploy-config -p pg-deploy-plan -p pgctl -p backup-daemon-rs
  cd tests && bunx vitest run unit/fresh-deploy-workflow.test.ts unit/deploy-launcher.test.ts
  bun scripts/project-design/build.ts
  bun scripts/project-design/build.ts --check
  bun scripts/project-design/check.ts
  git diff --check
  ```

---

## 11. Non-Negotiable Security Invariants Checklist

- [ ] **Zero Secret Leakage:** `DEPLOY_STATE_BACKUP_PASSPHRASE`, Google OAuth client secrets, refresh tokens, access tokens, Service Account private keys, `KMS_MASTER_KEY`, `OBJECT_STORAGE_KEK_KEYRING`, `BACKUP_ENCRYPTION_KEY_HEX`, and `internal-ca.key` must **never** appear in `pgctl.toml`, `plan.json`, `bundle-manifest.json`, `receipt.json`, CLI `argv`, stdout, stderr, or Drive `appProperties`.
- [ ] **`AUTO_GENERATE_MISSING_SECRETS=true` Hard-Forbidden in Production:** Production deployments (`DEPLOY_ENV=production`, `environment = "production"`, or omitted `DEPLOY_ENV`) must never generate missing secrets in `compile_env`, never load or write `.pgctl-state/<name>/generated-secrets.env`, and fail closed with `PRODUCTION_FORBIDS_AUTO_GENERATED_SECRETS` (no `--i-know-what-i-am-doing` bypass). Even in non-production, `DEPLOY_STATE_BACKUP_PASSPHRASE` and `DEPLOY_STATE_GDRIVE_*` are never auto-generated.
- [ ] **Ask, Never Bypass Missing Inputs (Engine + Agent Governance):** Missing sudo passwords, Google Drive credentials/folder IDs, state-backup passphrases, SSH keys, `known_hosts`, local PKI CAs, or required secrets must halt with `[INPUT_REQUIRED]` + `ACTION_FOR_AGENT: STOP IMMEDIATELY`; `pgctl` blocks agent-session `--skip-*` / `--rotate-certs` / `--allow-migration-without-backup` flags (`AGENT_BYPASS_FORBIDDEN`), and `AGENTS.md` + `.opencode/**` require agents to ask the user rather than bypassing.
- [ ] **Client-Side Encryption Before Cloud Egress:** Google Drive only ever receives `age::scrypt`-encrypted ciphertext (`.tar.zst.age`). Unencrypted tar streams must never touch network sockets or world-readable `/tmp` paths.
- [ ] **Identical Dual-Copy Custody:** The local `.tar.zst.age` archive and the Google Drive file must carry identical bytes and SHA-256 digests, verified by downloading back from Google Drive during Stage 6b.
- [ ] **Strict Unix File Permissions:** Local backup directories and drill scratch directories are `0700`; bundles, receipts, Service Account JSON files, `deploy.env`, `deploy.hydrated.env`, `secrets.*`, `known_hosts`, and `*.key` files are `0600` (`O_NOFOLLOW` / symlink refusal on secret reads).
- [ ] **Fail-Closed Before Remote Mutation:** Any failure in local archive write, Google Drive upload, Google Drive download, decryption, manifest/PKI verification (Stage 6b), or live server backup/restore drill (Stage 6c) must abort `pgctl up` with `EXIT_PRECONDITION` (`3`) **before** Stage 7 mutates any remote host.
- [ ] **Non-Bypassable Production Policy:** Production hard-refuses `AUTO_GENERATE_MISSING_SECRETS=true`, `DEPLOY_STATE_BACKUP_ENABLED=false`, `--skip-state-backup`, `--skip-pre-deploy-drill`, and `gdrive.endpoint_override`, even when `--i-know-what-i-am-doing` or `--human-approved-override` is passed.
