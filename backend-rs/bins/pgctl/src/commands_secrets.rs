//! `pgctl secrets …` — store, list, set, rotate and check (D4-T04).

#![forbid(unsafe_code)]

use std::path::PathBuf;

use crate::cli::{
    Cli, SecretsCommand, SecretsGetArgs, SecretsInitArgs, SecretsRotateArgs, SecretsSetArgs,
    SecretsStoreArgs,
};
use crate::commands::{Report, EXIT_FAILURE, EXIT_OK};
use crate::secrets::{read_stdin_value, SecretStore};

/// Default store path: `$PGCTL_SECRETS_FILE`, else `~/.config/pgctl/secrets.env`.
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
    explicit.clone().unwrap_or_else(default_store)
}

/// `pgctl secrets …`.
#[must_use]
pub fn run(cli: &Cli, command: &SecretsCommand) -> Report {
    match command {
        SecretsCommand::Init(args) => run_init(cli, args),
        SecretsCommand::List(args) => run_list(cli, args),
        SecretsCommand::Set(args) => run_set(cli, args),
        SecretsCommand::Get(args) => run_get(cli, args),
        SecretsCommand::Rotate(args) => run_rotate(cli, args),
        SecretsCommand::Check(args) => run_check(cli, args),
    }
}

fn load(path: &std::path::Path) -> Result<SecretStore, Report> {
    SecretStore::load(path).map_err(Report::failure)
}

fn run_init(cli: &Cli, args: &SecretsInitArgs) -> Report {
    let path = store_path(&args.store);
    match SecretStore::init(&path, args.force) {
        Ok(store) => {
            if cli.json {
                Report::ok(vec![serde_json::json!({
                    "store": path.display().to_string(),
                    "names": store.names(),
                })
                .to_string()])
            } else {
                Report::ok(vec![
                    format!("{} ready (mode 0600)", path.display()),
                    "add values with `pgctl secrets set <NAME>` (value on stdin)".to_owned(),
                    "move the file into secrets.age (`age -e -r <recipient>`) and delete it"
                        .to_owned(),
                ])
            }
        }
        Err(message) => Report::failure(message),
    }
}

fn run_list(cli: &Cli, args: &SecretsStoreArgs) -> Report {
    let path = store_path(&args.store);
    let store = match load(&path) {
        Ok(store) => store,
        Err(report) => return report,
    };
    if cli.json {
        let entries: Vec<serde_json::Value> = store
            .names()
            .iter()
            .map(|name| {
                serde_json::json!({
                    "name": name,
                    "fingerprint": store.fingerprint(name),
                })
            })
            .collect();
        return Report::ok(vec![serde_json::to_string_pretty(&serde_json::json!({
            "store": path.display().to_string(),
            "secrets": entries,
        }))
        .unwrap_or_else(|_| "{}".to_owned())]);
    }
    let mut lines = vec![format!(
        "{} ({} secret(s))",
        path.display(),
        store.names().len()
    )];
    for name in store.names() {
        let fingerprint = store
            .fingerprint(name)
            .unwrap_or_else(|| "sha256:unavailable".to_owned());
        lines.push(format!("  {name:<32} {fingerprint}"));
    }
    Report::ok(lines)
}

fn run_set(cli: &Cli, args: &SecretsSetArgs) -> Report {
    let path = store_path(&args.store);
    let mut store = match load(&path) {
        Ok(store) => store,
        // Setting the first value creates the store.
        Err(_) if !path.exists() => SecretStore {
            path: path.clone(),
            values: std::collections::BTreeMap::new(),
        },
        Err(report) => return report,
    };
    let value = match read_stdin_value() {
        Ok(value) => value,
        Err(message) => return Report::failure(message),
    };
    if let Err(message) = store.set(&args.name, &value) {
        return Report::failure(message);
    }
    if let Err(message) = store.save() {
        return Report::failure(message);
    }
    let name = args.name.trim().to_ascii_uppercase();
    let fingerprint = store
        .fingerprint(&name)
        .unwrap_or_else(|| "sha256:unavailable".to_owned());
    if cli.json {
        Report::ok(vec![serde_json::json!({
            "store": path.display().to_string(),
            "name": name,
            "fingerprint": fingerprint,
        })
        .to_string()])
    } else {
        Report::ok(vec![format!(
            "set {name} in {} ({fingerprint})",
            path.display()
        )])
    }
}

fn run_get(cli: &Cli, args: &SecretsGetArgs) -> Report {
    let path = store_path(&args.store);
    let store = match load(&path) {
        Ok(store) => store,
        Err(report) => return report,
    };
    let name = args.name.trim().to_ascii_uppercase();
    let Some(value) = store.values.get(&name) else {
        return Report::failure(format!("'{name}' is not in {}", path.display()));
    };
    if args.reveal {
        // Explicit opt-in only; this is the one place a value is printed.
        return Report::ok(vec![value.clone()]);
    }
    let fingerprint = store
        .fingerprint(&name)
        .unwrap_or_else(|| "sha256:unavailable".to_owned());
    if cli.json {
        Report::ok(vec![serde_json::json!({
            "name": name,
            "fingerprint": fingerprint,
            "revealed": false,
        })
        .to_string()])
    } else {
        Report::ok(vec![format!(
            "{name}: {fingerprint} (use --reveal to print the value)"
        )])
    }
}

fn run_rotate(cli: &Cli, args: &SecretsRotateArgs) -> Report {
    let path = store_path(&args.store);
    let mut store = match load(&path) {
        Ok(store) => store,
        Err(report) => return report,
    };
    match store.rotate(&args.name) {
        Ok(fingerprint) => {
            let name = args.name.trim().to_ascii_uppercase();
            let mut lines = vec![format!("rotated {name} ({fingerprint})")];
            if !cli.json {
                lines.push(
                    "restart every service that reads it, then update the copy in secrets.age"
                        .to_owned(),
                );
            }
            Report::ok(lines)
        }
        Err(message) => Report::failure(message),
    }
}

fn run_check(cli: &Cli, args: &SecretsStoreArgs) -> Report {
    let path = store_path(&args.store);
    let store = match load(&path) {
        Ok(store) => store,
        Err(report) => return report,
    };
    let weak = store.weak();
    let mut lines = vec![format!(
        "{}: {} secret(s), mode 0600, {} weak",
        path.display(),
        store.names().len(),
        weak.len()
    )];
    for (name, reason) in &weak {
        lines.push(format!("  {name}: {reason}"));
    }
    if cli.json {
        lines.push(
            serde_json::to_string_pretty(&serde_json::json!({
                "store": path.display().to_string(),
                "count": store.names().len(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    fn temp_store(dir: &std::path::Path) -> String {
        dir.join("secrets.env").display().to_string()
    }

    #[test]
    fn init_list_and_check_work_without_printing_values() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = temp_store(dir.path());
        let report =
            crate::commands::execute(&cli(&["pgctl", "secrets", "init", "--store", &store]));
        assert_eq!(report.exit, EXIT_OK);
        assert!(report.stdout[0].contains("0600"));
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
}
