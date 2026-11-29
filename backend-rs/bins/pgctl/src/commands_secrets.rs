//! `pgctl secrets …` — encrypted age store, list, set, rotate and verification (D4-T04).
//!
//! The store is an ASCII-armored age v1 file (`AGE_FILE`, default `secrets.age`) encrypted to
//! `age1…` recipients. It is decrypted in memory with the operator identity (`AGE_IDENTITY_FILE`,
//! default `secrets.agekey`); the legacy `NAME=value` staging file (`AGE_PLAINTEXT_FILE` or
//! `--store`) remains supported before encryption and after an explicit `decrypt`.
//!
//! This module never prints a value except `get --reveal`, and never prints an identity.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use crate::cli::{
    Cli, SecretsCommand, SecretsGetArgs, SecretsInitArgs, SecretsRotateArgs, SecretsSetArgs,
    SecretsStoreArgs,
};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK};
use crate::secrets::{
    fingerprint_value, generate, insert_secret, looks_like_age_file, normalise_secret_name,
    read_stdin_value, weak_values, SecretMap, SecretStore, SecretsPaths,
};

/// Default plaintext staging path: `$PGCTL_SECRETS_FILE`, else `~/.config/pgctl/secrets.env`.
#[must_use]
pub fn default_store() -> PathBuf {
    if let Some(path) = std::env::var_os("PGCTL_SECRETS_FILE") {
        return PathBuf::from(path);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config/pgctl/secrets.env")
}

fn store_path(explicit: &Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit {
        return path.clone();
    }
    if let Some(path) = std::env::var_os("PGCTL_SECRETS_FILE") {
        return PathBuf::from(path);
    }
    if let Some(path) = std::env::var_os("AGE_PLAINTEXT_FILE") {
        return PathBuf::from(path);
    }
    if std::env::var_os("AGE_FILE").is_some() {
        return SecretsPaths::from_env().plaintext_file;
    }
    default_store()
}

fn paths_for(explicit: &Option<PathBuf>) -> SecretsPaths {
    SecretsPaths::for_store(&store_path(explicit))
}

fn redacted(message: impl Into<String>) -> String {
    let message = message.into();
    crate::redact::redact_line(message.as_str())
}

fn load_map(paths: &SecretsPaths) -> Result<SecretMap, Report> {
    paths
        .load_map()
        .map_err(|message| Report::failure(redacted(message)))
}

fn save_map(paths: &SecretsPaths, map: &SecretMap) -> Result<(), Report> {
    paths
        .save_map(map)
        .map_err(|message| Report::failure(redacted(message)))
}

fn fingerprint_of(map: &SecretMap, name: &str) -> String {
    map.get(name)
        .map(String::as_str)
        .map(fingerprint_value)
        .unwrap_or_else(|| "sha256:unavailable".to_owned())
}

/// `pgctl secrets …`.
#[must_use]
pub fn run(cli: &Cli, command: &SecretsCommand) -> Report {
    match command {
        SecretsCommand::Init(args) => run_init(cli, args),
        SecretsCommand::Encrypt(args) => run_encrypt(cli, args),
        SecretsCommand::Decrypt(args) => run_decrypt(cli, args),
        SecretsCommand::List(args) => run_list(cli, args),
        SecretsCommand::Set(args) => run_set(cli, args),
        SecretsCommand::Get(args) => run_get(cli, args),
        SecretsCommand::Rotate(args) => run_rotate(cli, args),
        SecretsCommand::Check(args) => run_check(cli, args),
        SecretsCommand::Status(args) => run_status(cli, args),
        SecretsCommand::Verify(args) => run_verify(cli, args),
    }
}

/// `pgctl secrets init` — create the 0600 plaintext staging file and, when absent, an age identity
/// plus its public recipients file.
#[must_use]
pub fn run_init(cli: &Cli, args: &SecretsInitArgs) -> Report {
    let paths = paths_for(&args.store);
    if args.force && paths.encrypted() {
        return Report::failure(format!(
            "refusing --force while {} exists; decrypt and re-encrypt the store instead",
            paths.age_file.display()
        ));
    }
    let store = match SecretStore::init(&paths.plaintext_file, args.force) {
        Ok(store) => store,
        Err(message) => return Report::failure(redacted(message)),
    };
    let material = match paths.age_store().init_identity(args.force) {
        Ok(material) => material,
        Err(message) => return Report::failure(redacted(message)),
    };
    let state = if material.created {
        "generated"
    } else {
        "reused"
    };
    if cli.json {
        return Report::ok(vec![serde_json::json!({
            "store": paths.plaintext_file.display().to_string(),
            "age_file": paths.age_file.display().to_string(),
            "identity_file": material.identity_file.display().to_string(),
            "recipients_file": material.recipients_file.display().to_string(),
            "recipient": material.recipient,
            "identity": state,
            "names": store.names(),
        })
        .to_string()]);
    }
    Report::ok(vec![
        format!("{} ready (mode 0600)", paths.plaintext_file.display()),
        format!(
            "age identity {state}: {} (mode 0600, public {})",
            material.identity_file.display(),
            material.recipient
        ),
        format!(
            "recipients: {} (mode 0600)",
            material.recipients_file.display()
        ),
        format!(
            "add values with `pgctl secrets set <NAME>` (value on stdin), then run `pgctl secrets encrypt` (writes {})",
            paths.age_file.display()
        ),
    ])
}

/// `pgctl secrets list` — names and fingerprints only, from the merged store.
#[must_use]
pub fn run_list(cli: &Cli, args: &SecretsStoreArgs) -> Report {
    let paths = paths_for(&args.store);
    let map = match load_map(&paths) {
        Ok(map) => map,
        Err(report) => return report,
    };
    if cli.json {
        let entries: Vec<serde_json::Value> = map
            .iter()
            .map(|(name, value)| {
                serde_json::json!({
                    "name": name,
                    "fingerprint": fingerprint_value(value),
                })
            })
            .collect();
        return Report::ok(vec![serde_json::to_string_pretty(&serde_json::json!({
            "store": paths.active_store().display().to_string(),
            "age_file": paths.age_file.display().to_string(),
            "encrypted": paths.encrypted(),
            "secrets": entries,
        }))
        .unwrap_or_else(|_| "{}".to_owned())]);
    }
    let mut lines = vec![format!(
        "{} ({} secret(s){})",
        paths.active_store().display(),
        map.len(),
        if paths.encrypted() {
            ", age encrypted"
        } else {
            ""
        }
    )];
    for (name, value) in &map {
        lines.push(format!("  {name:<32} {}", fingerprint_value(value)));
    }
    Report::ok(lines)
}

/// `pgctl secrets set` — replace the whole map atomically (re-encrypting when an age store exists).
#[must_use]
pub fn run_set(cli: &Cli, args: &SecretsSetArgs) -> Report {
    let paths = paths_for(&args.store);
    let mut map = match load_map(&paths) {
        Ok(map) => map,
        Err(report) => return report,
    };
    let value = match read_stdin_value() {
        Ok(value) => value,
        Err(message) => return Report::failure(redacted(message)),
    };
    let name = match insert_secret(&mut map, &args.name, &value) {
        Ok(name) => name,
        Err(message) => return Report::failure(redacted(message)),
    };
    if let Err(report) = save_map(&paths, &map) {
        return report;
    }
    let fingerprint = fingerprint_of(&map, &name);
    if cli.json {
        return Report::ok(vec![serde_json::json!({
            "store": paths.active_store().display().to_string(),
            "encrypted": paths.encrypted(),
            "name": name,
            "fingerprint": fingerprint,
        })
        .to_string()]);
    }
    Report::ok(vec![format!(
        "set {name} in {} ({fingerprint})",
        paths.active_store().display()
    )])
}

/// `pgctl secrets get` — fingerprint, or the value with the explicit `--reveal` opt-in.
#[must_use]
pub fn run_get(cli: &Cli, args: &SecretsGetArgs) -> Report {
    let paths = paths_for(&args.store);
    let map = match load_map(&paths) {
        Ok(map) => map,
        Err(report) => return report,
    };
    let name = match normalise_secret_name(&args.name) {
        Ok(name) => name,
        Err(message) => return Report::failure(redacted(message)),
    };
    let Some(value) = map.get(&name) else {
        return Report::failure(format!(
            "'{name}' is not in {}",
            paths.active_store().display()
        ));
    };
    if args.reveal {
        // Explicit opt-in only; this is the one place a value is printed.
        return Report::ok(vec![value.clone()]);
    }
    let fingerprint = fingerprint_value(value);
    if cli.json {
        return Report::ok(vec![serde_json::json!({
            "name": name,
            "fingerprint": fingerprint,
            "revealed": false,
            "encrypted": paths.encrypted(),
        })
        .to_string()]);
    }
    Report::ok(vec![format!(
        "{name}: {fingerprint} (use --reveal to print the value)"
    )])
}

/// `pgctl secrets rotate` — generate a replacement and atomically re-encrypt the whole store.
#[must_use]
pub fn run_rotate(cli: &Cli, args: &SecretsRotateArgs) -> Report {
    let paths = paths_for(&args.store);
    let mut map = match load_map(&paths) {
        Ok(map) => map,
        Err(report) => return report,
    };
    let name = match normalise_secret_name(&args.name) {
        Ok(name) => name,
        Err(message) => return Report::failure(redacted(message)),
    };
    if !map.contains_key(&name) {
        return Report::failure(format!(
            "'{name}' is not in {}",
            paths.active_store().display()
        ));
    }
    let value = match generate() {
        Ok(value) => value,
        Err(message) => return Report::failure(redacted(message)),
    };
    map.insert(name.clone(), value);
    if let Err(report) = save_map(&paths, &map) {
        return report;
    }
    let fingerprint = fingerprint_of(&map, &name);
    let mut lines = vec![format!("rotated {name} ({fingerprint})")];
    if !cli.json {
        lines.push(format!(
            "restart every service that reads it; {} was replaced atomically",
            paths.active_store().display()
        ));
    }
    Report::ok(lines)
}

/// `pgctl secrets encrypt` — encrypt the plaintext staging file to the configured recipients.
///
/// When the plaintext file is absent and an age store exists, the store is re-encrypted to the
/// current recipients (recipient rotation).
#[must_use]
pub fn run_encrypt(cli: &Cli, args: &SecretsStoreArgs) -> Report {
    let paths = paths_for(&args.store);
    let (map, source) = if paths.plaintext_file.is_file() {
        match SecretStore::load(&paths.plaintext_file) {
            Ok(store) => (store.values, paths.plaintext_file.display().to_string()),
            Err(message) => return Report::failure(redacted(message)),
        }
    } else if paths.encrypted() {
        match paths.age_store().decrypt_map() {
            Ok(map) => (map, paths.age_file.display().to_string()),
            Err(message) => return Report::failure(redacted(message)),
        }
    } else {
        return Report::failure(format!(
            "{}: no plaintext store to encrypt (run `pgctl secrets init` and `pgctl secrets set`)",
            paths.plaintext_file.display()
        ));
    };
    let age_store = paths.age_store();
    let recipients = match age_store.recipients() {
        Ok(recipients) => recipients,
        Err(message) => return Report::failure(redacted(message)),
    };
    if let Err(message) = age_store.encrypt_map_to(&paths.age_file, &map) {
        return Report::failure(redacted(message));
    }
    if cli.json {
        return Report::ok(vec![serde_json::json!({
            "source": source,
            "age_file": paths.age_file.display().to_string(),
            "key_count": map.len(),
            "recipients": recipients,
        })
        .to_string()]);
    }
    Report::ok(vec![format!(
        "encrypted {} secret(s) from {source} to {} ({} recipient(s), mode 0600)",
        map.len(),
        paths.age_file.display(),
        recipients.len()
    )])
}

/// `pgctl secrets decrypt` — decrypt in memory. With `--store <PATH>` naming a plaintext file the
/// map is written there with mode 0600; otherwise key names and fingerprints are printed and no
/// plaintext touches the filesystem.
#[must_use]
pub fn run_decrypt(cli: &Cli, args: &SecretsStoreArgs) -> Report {
    let paths = paths_for(&args.store);
    let map = match paths.age_store().decrypt_map() {
        Ok(map) => map,
        Err(message) => return Report::failure(redacted(message)),
    };
    let output = args
        .store
        .as_ref()
        .filter(|path| !looks_like_age_file(path.as_path()));
    if let Some(path) = output {
        if let Err(message) = crate::secrets::write_private_map(path, &map) {
            return Report::failure(redacted(message));
        }
        if cli.json {
            return Report::ok(vec![serde_json::json!({
                "age_file": paths.age_file.display().to_string(),
                "store": path.display().to_string(),
                "key_count": map.len(),
            })
            .to_string()]);
        }
        return Report::ok(vec![format!(
            "decrypted {} secret(s) to {} (mode 0600)",
            map.len(),
            path.display()
        )]);
    }
    names_report(cli, &map, &paths.age_file, "decrypted")
}

/// `pgctl secrets status` (alias `verify`) — verify the age store, modes, recipients and drift.
#[must_use]
pub fn run_status(cli: &Cli, args: &SecretsStoreArgs) -> Report {
    let paths = paths_for(&args.store);
    if !paths.encrypted() {
        return Report::failure(format!(
            "{}: no encrypted age store (plaintext staging is {}); run `pgctl secrets encrypt`",
            paths.age_file.display(),
            paths.plaintext_file.display()
        ));
    }
    let summary = match paths.age_store().summary(Some(&paths.plaintext_file)) {
        Ok(summary) => summary,
        Err(message) => return Report::failure(redacted(message)),
    };
    let failures = summary.drifted.len() + summary.weak.len();
    if cli.json {
        return Report {
            exit: if failures == 0 { EXIT_OK } else { EXIT_FAILURE },
            stdout: vec![serde_json::to_string_pretty(&serde_json::json!({
                "ok": failures == 0,
                "summary": summary,
            }))
            .unwrap_or_else(|_| "{}".to_owned())],
            stderr: Vec::new(),
        };
    }
    let mut lines = vec![
        format!(
            "{}: {} secret(s), age v1, mode 0600, {}",
            summary.age_file, summary.key_count, summary.ciphertext_fingerprint
        ),
        format!(
            "identity: {} (public {})",
            summary.identity_file,
            if summary.identities.is_empty() {
                "none".to_owned()
            } else {
                summary.identities.join(", ")
            }
        ),
        format!(
            "recipients ({}) from {}: {}",
            summary.recipients.len(),
            summary.recipients_file,
            summary.recipients.join(", ")
        ),
    ];
    match &summary.plaintext_file {
        Some(path) => lines.push(format!(
            "plaintext staging: {path} ({} key(s), {} shared)",
            summary.plaintext_key_count, summary.shared_keys
        )),
        None => lines.push("plaintext staging: absent (decrypts in memory only)".to_owned()),
    }
    if !summary.age_only.is_empty() {
        lines.push(format!(
            "only in the age store: {}",
            summary.age_only.join(", ")
        ));
    }
    if !summary.plaintext_only.is_empty() {
        lines.push(format!(
            "only in plaintext (set/rotate will import it): {}",
            summary.plaintext_only.join(", ")
        ));
    }
    if !summary.drifted.is_empty() {
        lines.push(format!(
            "values differ between stores: {}",
            summary.drifted.join(", ")
        ));
    }
    for weak in &summary.weak {
        lines.push(format!("weak value {weak}"));
    }
    Report {
        exit: if failures == 0 { EXIT_OK } else { EXIT_FAILURE },
        stdout: lines,
        stderr: Vec::new(),
    }
}

/// `pgctl secrets verify` — alias of [`run_status`].
#[must_use]
pub fn run_verify(cli: &Cli, args: &SecretsStoreArgs) -> Report {
    run_status(cli, args)
}

/// `pgctl secrets check` — modes and weak values (from the merged store, decrypted in memory).
#[must_use]
pub fn run_check(cli: &Cli, args: &SecretsStoreArgs) -> Report {
    let paths = paths_for(&args.store);
    let map = match load_map(&paths) {
        Ok(map) => map,
        Err(report) => return report,
    };
    let weak = weak_values(&map);
    let mut lines = vec![format!(
        "{}: {} secret(s), mode 0600, {} weak{}",
        paths.active_store().display(),
        map.len(),
        weak.len(),
        if paths.encrypted() {
            " (age encrypted)"
        } else {
            ""
        }
    )];
    for (name, reason) in &weak {
        lines.push(format!("  {name}: {reason}"));
    }
    if cli.json {
        lines.push(
            serde_json::to_string_pretty(&serde_json::json!({
                "store": paths.active_store().display().to_string(),
                "age_file": paths.age_file.display().to_string(),
                "encrypted": paths.encrypted(),
                "count": map.len(),
                "weak": weak,
            }))
            .unwrap_or_else(|_| "{}".to_owned()),
        );
    }
    Report {
        exit: if weak.is_empty() {
            EXIT_OK
        } else {
            EXIT_FAILURE
        },
        stdout: lines,
        stderr: Vec::new(),
    }
}

fn names_report(cli: &Cli, map: &SecretMap, source: &Path, verb: &str) -> Report {
    if cli.json {
        let entries: Vec<serde_json::Value> = map
            .iter()
            .map(|(name, value)| {
                serde_json::json!({
                    "name": name,
                    "fingerprint": fingerprint_value(value),
                })
            })
            .collect();
        return Report::ok(vec![serde_json::to_string_pretty(&serde_json::json!({
            "source": source.display().to_string(),
            "keys": entries,
        }))
        .unwrap_or_else(|_| "{}".to_owned())]);
    }
    let mut lines = vec![format!(
        "{verb} {} secret(s) from {} (names only; pass `--store <PATH>` to write plaintext)",
        map.len(),
        source.display()
    )];
    for (name, value) in map {
        lines.push(format!("  {name:<32} {}", fingerprint_value(value)));
    }
    Report::ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;
    use std::path::Path;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn temp_store(dir: &std::path::Path) -> String {
        dir.join("secrets.env").display().to_string()
    }

    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777
    }

    #[test]
    fn init_list_and_check_work_without_printing_values() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = temp_store(dir.path());
        let report =
            crate::commands::execute(&cli(&["pgctl", "secrets", "init", "--store", &store]));
        assert_eq!(report.exit, EXIT_OK);
        assert!(report.stdout[0].contains("0600"));
        assert!(dir.path().join("secrets.agekey").is_file());
        assert_eq!(mode(&dir.path().join("secrets.agekey")), 0o600);
        assert!(dir.path().join("secrets.age.recipients").is_file());
        let report = crate::commands::execute(&cli(&[
            "pgctl", "secrets", "list", "--store", &store, "--json",
        ]));
        assert_eq!(report.exit, EXIT_OK);
        assert!(report.stdout[0].contains("\"secrets\""));
        let report =
            crate::commands::execute(&cli(&["pgctl", "secrets", "check", "--store", &store]));
        assert_eq!(report.exit, EXIT_OK);
    }

    #[test]
    fn get_hides_the_value_unless_revealed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("secrets.env");
        let mut store = SecretStore::init(&path, false).expect("init");
        store
            .set("DB_PASSWORD", "Kf9#mQ2vLx7$Rw4nZt8B")
            .expect("set");
        store.save().expect("save");
        let store_arg = path.display().to_string();

        let hidden = crate::commands::execute(&cli(&[
            "pgctl",
            "secrets",
            "get",
            "DB_PASSWORD",
            "--store",
            &store_arg,
        ]));
        assert_eq!(hidden.exit, EXIT_OK);
        assert!(!hidden.stdout.join("\n").contains("Kf9#mQ2vLx7"));
        assert!(hidden.stdout.join("\n").contains("sha256:"));

        let revealed = crate::commands::execute(&cli(&[
            "pgctl",
            "secrets",
            "get",
            "DB_PASSWORD",
            "--store",
            &store_arg,
            "--reveal",
        ]));
        assert_eq!(revealed.stdout, vec!["Kf9#mQ2vLx7$Rw4nZt8B".to_owned()]);

        let missing = crate::commands::execute(&cli(&[
            "pgctl", "secrets", "get", "NOPE", "--store", &store_arg,
        ]));
        assert_eq!(missing.exit, EXIT_FAILURE);
    }

    #[test]
    fn a_world_readable_store_fails_the_check() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("secrets.env");
        std::fs::write(&path, "DB_PASSWORD=abc\n").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("mode");
        }
        let report = crate::commands::execute(&cli(&[
            "pgctl",
            "secrets",
            "check",
            "--store",
            path.to_str().unwrap_or_default(),
        ]));
        assert_eq!(report.exit, EXIT_FAILURE);
        assert!(report.stderr.join("\n").contains("0600"));
    }

    #[test]
    fn encrypt_list_status_and_decrypt_round_trip_hide_values() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("secrets.env");
        let age_path = dir.path().join("secrets.age");
        let secret = "Kf9#mQ2vLx7$Rw4nZt8B";
        let mut store = SecretStore::init(&env_path, false).expect("init");
        store.set("DB_PASSWORD", secret).expect("set");
        store.save().expect("save");
        let env_arg = env_path.display().to_string();

        let init = crate::commands::execute(&cli(&[
            "pgctl", "secrets", "init", "--store", &env_arg,
        ]));
        assert_eq!(init.exit, EXIT_OK, "{init:?}");

        let encrypted = crate::commands::execute(&cli(&[
            "pgctl",
            "secrets",
            "encrypt",
            "--store",
            &env_arg,
            "--json",
        ]));
        assert_eq!(encrypted.exit, EXIT_OK, "{encrypted:?}");
        assert!(!encrypted.stdout.join("\n").contains(secret));
        assert!(age_path.is_file());
        assert_eq!(mode(&age_path), 0o600);
        let text = std::fs::read_to_string(&age_path).expect("read");
        assert!(text.starts_with("-----BEGIN AGE ENCRYPTED FILE-----"));

        // Removing the plaintext proves list/get/status decrypt in memory.
        std::fs::remove_file(&env_path).expect("remove plaintext");
        let age_arg = age_path.display().to_string();
        let list = crate::commands::execute(&cli(&[
            "pgctl", "secrets", "list", "--store", &age_arg, "--json",
        ]));
        assert_eq!(list.exit, EXIT_OK, "{list:?}");
        let listed = list.stdout.join("\n");
        assert!(listed.contains("DB_PASSWORD"));
        assert!(listed.contains("\"encrypted\": true"));
        assert!(!listed.contains(secret));

        let get = crate::commands::execute(&cli(&[
            "pgctl",
            "secrets",
            "get",
            "DB_PASSWORD",
            "--store",
            &age_arg,
        ]));
        assert_eq!(get.exit, EXIT_OK);
        assert!(!get.stdout.join("\n").contains(secret));

        let status = crate::commands::execute(&cli(&[
            "pgctl", "secrets", "status", "--store", &age_arg,
        ]));
        assert_eq!(status.exit, EXIT_OK, "{status:?}");
        assert!(!status.stdout.join("\n").contains(secret));

        let decrypted = crate::commands::execute(&cli(&[
            "pgctl",
            "secrets",
            "decrypt",
            "--store",
            &env_arg,
        ]));
        assert_eq!(decrypted.exit, EXIT_OK, "{decrypted:?}");
        assert!(!decrypted.stdout.join("\n").contains(secret));
        assert_eq!(mode(&env_path), 0o600);
        let reloaded = SecretStore::load(&env_path).expect("load");
        assert_eq!(
            reloaded.values.get("DB_PASSWORD").map(String::as_str),
            Some(secret)
        );
    }

    #[test]
    fn status_rejects_a_tampered_store_without_leaking_values() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env_path = dir.path().join("secrets.env");
        let age_path = dir.path().join("secrets.age");
        let secret = "Kf9#mQ2vLx7$Rw4nZt8B";
        let mut store = SecretStore::init(&env_path, false).expect("init");
        store.set("DB_PASSWORD", secret).expect("set");
        store.save().expect("save");
        let env_arg = env_path.display().to_string();
        let init = crate::commands::execute(&cli(&[
            "pgctl", "secrets", "init", "--store", &env_arg,
        ]));
        assert_eq!(init.exit, EXIT_OK, "{init:?}");
        let encrypted = crate::commands::execute(&cli(&[
            "pgctl",
            "secrets",
            "encrypt",
            "--store",
            &env_arg,
        ]));
        assert_eq!(encrypted.exit, EXIT_OK, "{encrypted:?}");

        crate::util::write_atomic(&age_path, b"not an age file\n", 0o600).expect("tamper");
        let age_arg = age_path.display().to_string();
        let status = crate::commands::execute(&cli(&[
            "pgctl", "secrets", "status", "--store", &age_arg,
        ]));
        assert_eq!(status.exit, EXIT_FAILURE);
        assert!(!status.stdout.join("\n").contains(secret));
        assert!(!status.stderr.join("\n").contains(secret));

        let list = crate::commands::execute(&cli(&[
            "pgctl", "secrets", "list", "--store", &age_arg,
        ]));
        assert_eq!(list.exit, EXIT_FAILURE);
        assert!(!list.stderr.join("\n").contains(secret));
    }
}
