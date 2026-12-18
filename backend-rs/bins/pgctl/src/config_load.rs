//! Unified configuration and secret loader for `.env` (v3 single source of truth) and
//! `pgctl.toml` documents.
//!
//! All `pgctl` commands (`validate`, `plan`, `preflight`, `provision`, `deploy`, `up`, `verify`,
//! `firewall`, `pki`, `rollback`, `status`, `logs`) resolve their configuration through
//! [`load_deployment_source`]. When given `--env <PATH>` (or an `.env*` file or auto-discovered
//! `deploy.env`), the file is compiled entirely in memory into `(PgctlConfig, SecretMap)` without
//! requiring an intermediate checked-in `pgctl.toml`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pg_deploy_config::{
    compile_env, generate_env_template, parse_env_file, save_toml_file, validate, validate_secrets,
    ConfigProblem, EnvPreset, PgctlConfig, StorageOverrides,
};
use pg_deploy_plan::storage::{parse_storage_document, StorageConfigFile};

use crate::cli::Cli;
use crate::commands::{Report, EXIT_OK, EXIT_PRECONDITION};
use crate::redact;
use crate::secrets::{self, AgeStore, SecretMap, SecretStore};
use crate::util;

/// Error returned by [`load_deployment_source`].
#[derive(Debug, Clone)]
pub enum LoadError {
    /// No `--env`, `--file`, `--config`, or auto-discovered config was present (maps to exit 2).
    NoSource(String),
    /// A config/env file was found/specified, but reading or parsing failed (maps to exit 1).
    InvalidSource(String),
    /// A secret-store precondition failed (maps to exit 3).
    SecretsPrecondition(String),
}

impl LoadError {
    /// Convert into a CLI [`Report`] matching pgctl's exit-code contract.
    #[must_use]
    pub fn into_report(self) -> Report {
        match self {
            Self::NoSource(msg) => Report::usage(redact::redact_line(&msg)),
            Self::InvalidSource(msg) => Report::failure(redact::redact_line(&msg)),
            Self::SecretsPrecondition(msg) => Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![redact::redact_line(&msg)],
            },
        }
    }
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSource(s) | Self::InvalidSource(s) | Self::SecretsPrecondition(s) => {
                f.write_str(s)
            }
        }
    }
}

/// Complete resolved deployment state ready for planning, preflight, provisioning, and release.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct LoadedDeployment {
    pub config: PgctlConfig,
    pub overrides: StorageOverrides,
    pub secrets: SecretMap,
    pub generated_secrets: Vec<String>,
    pub problems: Vec<ConfigProblem>,
    pub source_path: PathBuf,
    pub is_env_source: bool,
    pub state_root: PathBuf,
    pub source_sha256: Option<String>,
}

impl LoadedDeployment {
    /// Convert into `pg_deploy_plan::storage::StorageConfigFile` for provisioner planners.
    #[must_use]
    pub fn storage_file(&self) -> StorageConfigFile {
        StorageConfigFile {
            config: self.config.clone(),
            overrides: self.overrides.clone(),
        }
    }

    /// Persist a non-secret `compiled.pgctl.toml` (0600) and private `secrets.env` (0600) under
    /// `state_root` for inspection and cross-run secret stability.
    pub fn materialize_state(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.state_root).map_err(|e| {
            format!(
                "cannot create deployment state directory {}: {e}",
                self.state_root.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ =
                std::fs::set_permissions(&self.state_root, std::fs::Permissions::from_mode(0o700));
        }
        let compiled_toml = self.state_root.join("compiled.pgctl.toml");
        save_toml_file(&compiled_toml, &self.config).map_err(|e| e.to_string())?;
        if !self.secrets.is_empty() {
            let secrets_file = self.state_root.join("secrets.env");
            secrets::write_private_map(&secrets_file, &self.secrets)?;
            let age_file = self.state_root.join("secrets.age");
            let key_file = self.state_root.join("secrets.agekey");
            let pub_file = self.state_root.join("secrets.agepub");
            let age_store = AgeStore::new(age_file.clone(), key_file, pub_file);
            age_store.init_identity(false)?;
            age_store.encrypt_map_to(&age_file, &self.secrets)?;
        }
        Ok(())
    }

    /// Persist newly auto-generated internal secrets so subsequent runs remain idempotent.
    pub fn persist_generated_secrets(&self) -> Result<(), String> {
        if self.config.is_production() {
            if !self.generated_secrets.is_empty() {
                return Err(
                    "AUTO_GENERATE_MISSING_SECRETS is strictly forbidden in production; refusing to write generated-secrets.env"
                        .to_owned(),
                );
            }
            return Ok(());
        }
        if self.generated_secrets.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.state_root).map_err(|e| {
            format!(
                "cannot create deployment state directory {}: {e}",
                self.state_root.display()
            )
        })?;
        let gen_path = self.state_root.join("generated-secrets.env");
        let mut gen_map = if gen_path.exists() {
            SecretStore::load(&gen_path)
                .map(|s| s.values)
                .unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        for name in &self.generated_secrets {
            let upper = name.to_ascii_uppercase();
            if let Some(val) = self.secrets.get(&upper) {
                gen_map.insert(upper, val.clone());
            }
        }
        secrets::write_private_map(&gen_path, &gen_map)
    }

    /// Default path for the deployment-local `known_hosts` file when none is explicitly set.
    #[must_use]
    #[allow(dead_code)]
    pub fn resolve_known_hosts(&self, explicit: Option<&Path>) -> Option<PathBuf> {
        if let Some(p) = explicit {
            return Some(p.to_path_buf());
        }
        let local = self.state_root.join("known_hosts");
        Some(local)
    }

    /// Default path for per-host locks when none is explicitly set.
    #[must_use]
    #[allow(dead_code)]
    pub fn resolve_locks_dir(&self, explicit: Option<&Path>) -> PathBuf {
        explicit
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.state_root.join("locks"))
    }

    /// Check whether configuration validation produced fatal errors.
    #[must_use]
    #[allow(dead_code)]
    pub fn has_errors(&self) -> bool {
        pg_deploy_config::has_errors(&self.problems)
    }
}

/// Detect whether `path` refers to a `.env` file rather than TOML.
#[must_use]
pub fn is_env_path(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.ends_with(".toml") {
        return false;
    }
    name == ".env"
        || name.ends_with(".env")
        || name.starts_with(".env.")
        || name.starts_with("deploy.env")
        || name.contains(".env.")
}

/// Discover default config path when neither `--env` nor `--file` nor `--config` is specified.
#[must_use]
pub fn discover_default_source() -> Option<PathBuf> {
    for candidate in ["deploy.env", "deploy/deploy.env", "pgctl.toml"] {
        let p = PathBuf::from(candidate);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Compute `.pgctl-state/<deployment.name>` next to the config file's parent directory.
#[must_use]
pub fn state_dir_for(source_path: &Path, deployment_name: &str) -> PathBuf {
    let base = source_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let safe_name = if deployment_name.trim().is_empty() {
        "payment-gateway"
    } else {
        deployment_name.trim()
    };
    base.join(".pgctl-state").join(safe_name)
}

/// Load a deployment from `--env`, `--file`, `--config`, or auto-discovered `.env` / `pgctl.toml`.
pub fn load_deployment_source(
    cli: &Cli,
    explicit_file: Option<&Path>,
    explicit_secrets: Option<&Path>,
) -> Result<LoadedDeployment, LoadError> {
    let (source_path, forced_env) = if let Some(env_path) = &cli.env {
        (env_path.clone(), true)
    } else if let Some(file_path) = explicit_file {
        (file_path.to_path_buf(), is_env_path(file_path))
    } else if let Some(cfg_path) = &cli.config {
        (cfg_path.clone(), is_env_path(cfg_path))
    } else if let Some(found) = discover_default_source() {
        let is_env = is_env_path(&found);
        (found, is_env)
    } else {
        return Err(LoadError::NoSource(
            "this command requires --file <PATH>, --env <PATH>, or the global --config <PATH> (or create deploy.env / pgctl.toml in the working directory)"
                .to_owned(),
        ));
    };

    if forced_env {
        load_from_env(&source_path, explicit_secrets)
    } else {
        load_from_toml(&source_path, explicit_secrets)
    }
}

fn load_from_env(
    env_path: &Path,
    explicit_secrets: Option<&Path>,
) -> Result<LoadedDeployment, LoadError> {
    let mut raw_env = parse_env_file(env_path).map_err(|e| {
        LoadError::InvalidSource(format!("cannot read {}: {e}", env_path.display()))
    })?;

    let initial_name = raw_env
        .get("DEPLOY_NAME")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "payment-gateway".to_owned());
    let state_root = state_dir_for(env_path, &initial_name);

    let initial_env = raw_env
        .get("DEPLOY_ENV")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let is_prod_env = initial_env.is_empty() || initial_env == "production";

    // Re-use previously generated internal secrets for idempotency unless overridden in `.env`.
    // Production deployments must NEVER load or rely on `generated-secrets.env`.
    let gen_path = state_root.join("generated-secrets.env");
    if gen_path.exists() {
        if is_prod_env {
            return Err(LoadError::SecretsPrecondition(format!(
                "refusing to load {} for production: move all durable secrets (KMS_MASTER_KEY, OBJECT_STORAGE_LIVE_KEK_KEYRING, OBJECT_STORAGE_SANDBOX_KEK_KEYRING, BACKUP_ENCRYPTION_KEY_HEX, DB/Redis passwords) into {} (or secrets.age) and remove generated-secrets.env",
                gen_path.display(),
                env_path.display()
            )));
        }
        if let Ok(store) = SecretStore::load(&gen_path) {
            for (k, v) in store.values {
                raw_env
                    .entry(k)
                    .and_modify(|existing| {
                        if existing.trim().is_empty() {
                            *existing = v.clone();
                        }
                    })
                    .or_insert(v);
            }
        }
    }

    let mut compiled = compile_env(&raw_env);
    let final_state_root = state_dir_for(env_path, &compiled.config.deployment.name);
    let explicit_pki_dir = raw_env
        .get("TLS_PKI_DIR")
        .is_some_and(|v| !v.trim().is_empty());
    if !explicit_pki_dir {
        compiled.config.tls.pki_dir = default_env_pki_dir(env_path, &final_state_root)
            .display()
            .to_string();
    }

    let mut secret_map: SecretMap = SecretMap::new();
    for (k, v) in &compiled.secrets {
        secret_map.insert(k.to_ascii_uppercase(), v.clone());
    }
    if let Some(sec_path) = explicit_secrets {
        let overlay =
            secrets::load_secret_map_at(sec_path).map_err(LoadError::SecretsPrecondition)?;
        secret_map.extend(overlay);
    }

    let overrides = compiled.config.storage.clone();
    let loaded = LoadedDeployment {
        config: compiled.config,
        overrides,
        secrets: secret_map,
        generated_secrets: compiled.generated_secrets,
        problems: compiled.problems,
        source_path: env_path.to_path_buf(),
        is_env_source: true,
        state_root: final_state_root,
        source_sha256: Some(compiled.source_sha256),
    };
    Ok(loaded)
}

/// Resolve an operator sudo password for `host`: first from `host.sudo_password` (`secret:<name>`
/// in `secrets`), then from the process environment variable `sudo_password_env`.
#[must_use]
pub fn resolve_sudo_password(
    host: &pg_deploy_config::Host,
    secrets: Option<&SecretMap>,
    sudo_password_env: &str,
) -> Option<String> {
    if let (Some(ref_val), Some(map)) = (&host.sudo_password, secrets) {
        let key = ref_val.strip_prefix("secret:").unwrap_or(ref_val);
        if let Some(found) = map.get(&key.to_ascii_uppercase()).or_else(|| map.get(key)) {
            if !found.trim().is_empty() {
                return Some(found.clone());
            }
        }
    }
    std::env::var(sudo_password_env)
        .ok()
        .filter(|s| !s.is_empty())
}

fn default_env_pki_dir(env_path: &Path, state_root: &Path) -> PathBuf {
    let env_dir = env_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let sibling_pki = env_dir.join("pki");
    if sibling_pki.is_dir() {
        return sibling_pki;
    }
    let system_pki = Path::new("/etc/pg/pki");
    if system_pki.join("internal-ca.crt").is_file()
        && nix::unistd::access(system_pki, nix::unistd::AccessFlags::W_OK).is_ok()
    {
        return system_pki.to_path_buf();
    }
    state_root.join("pki")
}

fn load_from_toml(
    toml_path: &Path,
    explicit_secrets: Option<&Path>,
) -> Result<LoadedDeployment, LoadError> {
    let text = std::fs::read_to_string(toml_path).map_err(|e| {
        LoadError::InvalidSource(format!("cannot read {}: {e}", toml_path.display()))
    })?;
    let parsed =
        parse_storage_document(&text).map_err(|e| LoadError::InvalidSource(e.to_string()))?;
    let state_root = state_dir_for(toml_path, &parsed.config.deployment.name);

    let parent_dir = toml_path.parent().unwrap_or_else(|| Path::new("."));
    let sibling_age = parent_dir.join("secrets.age");
    let sibling_env = parent_dir.join("secrets.env");
    let secret_map = if let Some(path) = explicit_secrets {
        secrets::load_secret_map_at(path).map_err(LoadError::SecretsPrecondition)?
    } else if let Some(age_rel) = &parsed.config.secrets.age_file {
        let age_path = if Path::new(age_rel).is_absolute() {
            PathBuf::from(age_rel)
        } else {
            parent_dir.join(age_rel)
        };
        if age_path.exists() {
            secrets::load_secret_map_at(&age_path).unwrap_or_default()
        } else if sibling_age.exists() {
            secrets::load_secret_map_at(&sibling_age).unwrap_or_default()
        } else if sibling_env.exists() {
            secrets::load_secret_map_at(&sibling_env).unwrap_or_default()
        } else {
            secrets::load_secret_map().unwrap_or_default()
        }
    } else if sibling_age.exists() {
        secrets::load_secret_map_at(&sibling_age).unwrap_or_default()
    } else if sibling_env.exists() {
        secrets::load_secret_map_at(&sibling_env).unwrap_or_default()
    } else {
        secrets::load_secret_map().unwrap_or_default()
    };

    let mut problems = validate(&parsed.config);
    if !secret_map.is_empty() {
        let lower: BTreeMap<String, String> = secret_map
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
            .collect();
        problems.extend(validate_secrets(&parsed.config, &lower));
    }

    Ok(LoadedDeployment {
        config: parsed.config,
        overrides: parsed.overrides,
        secrets: secret_map,
        generated_secrets: Vec::new(),
        problems,
        source_path: toml_path.to_path_buf(),
        is_env_source: false,
        state_root,
        source_sha256: None,
    })
}

/// Implement `pgctl env init --preset <PRESET> --out <PATH>`.
pub fn run_env_init(cli: &Cli, preset_str: &str, out: &Path, force: bool) -> Report {
    let preset = match preset_str.to_ascii_lowercase().as_str() {
        "single" | "single-server" | "dev" | "development" => EnvPreset::SingleServer,
        "staging" | "stage" => EnvPreset::Staging,
        "prod" | "production" | "production-ha" | "ha" => EnvPreset::ProductionHa,
        other => {
            return Report::usage(format!(
                "unknown preset '{other}': expected single-server, staging, or production-ha"
            ));
        }
    };
    if out.exists() && !force {
        return Report::failure(format!(
            "{} already exists; pass --force to overwrite",
            out.display()
        ));
    }
    let content = generate_env_template(preset);
    if let Err(err) = util::write_atomic(out, content.as_bytes(), 0o600) {
        return Report::failure(redact::redact_line(&format!(
            "cannot write {}: {err}",
            out.display()
        )));
    }
    if cli.json {
        Report::ok(vec![serde_json::json!({
            "ok": true,
            "out": out.display().to_string(),
            "preset": preset_str,
        })
        .to_string()])
    } else {
        Report {
            exit: EXIT_OK,
            stdout: vec![format!(
                "wrote {} template ({preset_str}) with mode 0600",
                out.display()
            )],
            stderr: Vec::new(),
        }
    }
}

/// Format problem diagnostics cleanly without exposing any secret values.
#[must_use]
#[allow(dead_code)]
pub fn format_problems(problems: &[ConfigProblem]) -> (Vec<String>, Vec<String>, usize, usize) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut errors = 0usize;
    let mut warnings = 0usize;
    for problem in problems {
        let line = redact::redact_line(&problem.to_string());
        if problem.is_error() {
            errors += 1;
            stderr.push(line);
        } else {
            warnings += 1;
            stdout.push(line);
        }
    }
    (stdout, stderr, errors, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn is_env_path_distinguishes_env_from_toml() {
        assert!(is_env_path(Path::new("deploy.env")));
        assert!(is_env_path(Path::new("deploy/deploy.env.testserver.local")));
        assert!(is_env_path(Path::new(".env.prod")));
        assert!(!is_env_path(Path::new("pgctl.toml")));
        assert!(!is_env_path(Path::new("deploy/pgctl.staging.toml")));
    }

    #[test]
    fn env_source_compiles_and_reuses_generated_secrets() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let env_path = tmp.path().join("deploy.env");
        std::fs::write(
            &env_path,
            "\
DEPLOY_NAME=test-gw
DEPLOY_ENV=development
DEPLOY_TARGET_HOST=127.0.0.1
AUTO_GENERATE_MISSING_SECRETS=true
DEPLOY_STATE_BACKUP_ENABLED=false
PG_MANAGE_VIA_SSH=true
MERCHANT_SSL_MODE=self_signed
CHECKOUT_SSL_MODE=self_signed
",
        )
        .expect("write env");

        let cli = Cli::try_parse_from(["pgctl", "--env", env_path.to_str().unwrap(), "plan"])
            .expect("cli parse");

        let loaded1 = load_deployment_source(&cli, None, None).expect("first load");
        assert!(!loaded1.generated_secrets.is_empty());
        assert!(!loaded1.has_errors(), "{:?}", loaded1.problems);
        loaded1
            .persist_generated_secrets()
            .expect("persist generated");
        let pg_pw1 = loaded1
            .secrets
            .get("PG_DB_PASSWORD")
            .expect("generated pg pw")
            .clone();

        let loaded2 = load_deployment_source(&cli, None, None).expect("second load");
        assert_eq!(
            loaded2.secrets.get("PG_DB_PASSWORD").map(String::as_str),
            Some(pg_pw1.as_str())
        );
    }

    #[test]
    fn env_source_uses_sibling_or_state_pki_dir_when_unset() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let env_path = tmp.path().join("deploy.env");
        std::fs::write(
            &env_path,
            "DEPLOY_NAME=pki-box\nDEPLOY_ENV=development\nDEPLOY_TARGET_HOST=127.0.0.1\nAUTO_GENERATE_MISSING_SECRETS=true\n",
        )
        .expect("write env");
        let cli = Cli::try_parse_from(["pgctl", "--env", env_path.to_str().unwrap(), "plan"])
            .expect("cli parse");

        let loaded_state = load_deployment_source(&cli, None, None).expect("load without pki");
        assert_eq!(
            PathBuf::from(&loaded_state.config.tls.pki_dir),
            loaded_state.state_root.join("pki")
        );

        let sibling_pki = tmp.path().join("pki");
        std::fs::create_dir_all(&sibling_pki).expect("create sibling pki");
        let loaded_sibling = load_deployment_source(&cli, None, None).expect("load with sibling");
        assert_eq!(
            PathBuf::from(&loaded_sibling.config.tls.pki_dir),
            sibling_pki
        );
    }
}
