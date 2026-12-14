//! `pgctl state …`: control-host deployment state backup, Google Drive mirror, and bare-metal
//! disaster-recovery CLI.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::{IsTerminal, Read};
use std::path::Path;

use pg_deploy_config::{parse_env_file, GdriveAuthMode, GdriveBackupConfig};
use secrecy::SecretString;

use crate::cli::{
    Cli, StateBackupArgs, StateCommand, StateDrillArgs, StateGdriveAuthArgs, StateListArgs,
    StateRestoreArgs,
};
use crate::commands::{Report, EXIT_PRECONDITION};
use crate::config_load::load_deployment_source;
use crate::secrets::SecretMap;
use crate::state_backup::bundle::{
    build_and_seal_bundle, open_and_unpack_bundle, set_dir_mode_0700, BundleBuildOptions,
    DEFAULT_SCRYPT_WORK_FACTOR,
};
use crate::state_backup::drill::run_bundle_restore_drill;
use crate::state_backup::gdrive::GdriveClient;
use crate::state_backup::gdrive_auth::run_loopback_oauth;
use crate::state_backup::{
    prune_local_bundles, resolve_local_backup_dir, resolve_passphrase, save_receipt,
    StateBackupReceipt,
};
use crate::util;

/// Execute `pgctl state <subcommand>`.
#[must_use]
pub fn run(cli: &Cli, command: &StateCommand) -> Report {
    match command {
        StateCommand::GdriveAuth(args) => run_gdrive_auth(cli, args),
        StateCommand::Backup(args) => run_backup(cli, args),
        StateCommand::Drill(args) => run_drill(cli, args),
        StateCommand::List(args) => run_list(cli, args),
        StateCommand::Restore(args) => run_restore(cli, args),
    }
}

fn block_tokio<F: std::future::Future<Output = Result<T, String>>, T>(fut: F) -> Result<T, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("create async runtime: {e}"))?;
    rt.block_on(fut)
}

fn read_stdin_trimmed() -> Result<String, String> {
    let mut buf = String::new();
    std::io::stdin()
        .read_to_string(&mut buf)
        .map_err(|e| format!("read stdin: {e}"))?;
    let trimmed = buf.trim().to_owned();
    if trimmed.is_empty() {
        return Err("stdin input was empty".to_owned());
    }
    Ok(trimmed)
}

fn resolve_recovery_passphrase(passphrase_stdin: bool) -> Result<SecretString, String> {
    if passphrase_stdin {
        return Ok(SecretString::from(read_stdin_trimmed()?));
    }
    if let Ok(val) = std::env::var("PGCTL_STATE_BACKUP_PASSPHRASE") {
        if !val.trim().is_empty() {
            return Ok(SecretString::from(val));
        }
    }
    if std::io::stdin().is_terminal() && std::io::stderr().is_terminal() {
        eprint!("Enter state backup passphrase: ");
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .map_err(|e| format!("read passphrase: {e}"))?;
        let trimmed = line.trim().to_owned();
        if !trimmed.is_empty() {
            return Ok(SecretString::from(trimmed));
        }
    }
    Err(crate::agent_guard::format_input_required(
        "STATE_BACKUP_PASSPHRASE_REQUIRED",
        "state_backup.passphrase",
        "state backup passphrase is required to decrypt the bundle",
        "PGCTL_STATE_BACKUP_PASSPHRASE (or --passphrase-stdin)",
    ))
}

fn run_gdrive_auth(cli: &Cli, args: &StateGdriveAuthArgs) -> Report {
    let client_id = match args.client_id.clone().or_else(|| {
        std::env::var("DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
    }) {
        Some(id) => id,
        None => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![crate::agent_guard::format_input_required(
                    "STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE",
                    "state_backup.gdrive.oauth_client_id",
                    "OAuth 2.0 Client ID is required for `pgctl state gdrive-auth`",
                    "--client-id <GOOGLE_OAUTH_CLIENT_ID>",
                )],
            };
        }
    };

    let client_secret = if args.client_secret_stdin {
        match read_stdin_trimmed() {
            Ok(v) => SecretString::from(v),
            Err(e) => return Report::failure(e),
        }
    } else if let Ok(v) = std::env::var("DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET") {
        if v.trim().is_empty() {
            return Report::failure("DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET is empty");
        }
        SecretString::from(v)
    } else {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![crate::agent_guard::format_input_required(
                "STATE_BACKUP_GDRIVE_AUTH_INCOMPLETE",
                "state_backup.gdrive.oauth_client_secret",
                "OAuth 2.0 Client Secret is required",
                "--client-secret-stdin or DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_SECRET",
            )],
        };
    };

    let out_env = args
        .out_env
        .clone()
        .or_else(|| cli.env.clone())
        .or_else(|| cli.config.clone());

    let res = block_tokio(run_loopback_oauth(
        &client_id,
        &client_secret,
        Some(&args.create_folder),
        args.existing_folder_id.as_deref(),
        out_env.as_deref(),
    ));
    match res {
        Ok(outcome) => {
            if cli.json {
                Report::ok(vec![serde_json::json!({
                    "ok": true,
                    "folder_id": outcome.folder_id,
                    "updated_env": outcome.updated_env_path,
                })
                .to_string()])
            } else {
                let mut lines = vec![format!(
                    "Google Drive OAuth configured (folder_id={})",
                    outcome.folder_id
                )];
                if let Some(p) = outcome.updated_env_path {
                    lines.push(format!("updated {p} (mode 0600)"));
                }
                Report::ok(lines)
            }
        }
        Err(e) => Report::failure(crate::redact::redact_line(&e)),
    }
}

fn run_backup(cli: &Cli, args: &StateBackupArgs) -> Report {
    let loaded = match load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()) {
        Ok(l) => l,
        Err(e) => return e.into_report(),
    };
    if loaded.config.is_production() && args.local_only {
        return Report {
            exit: EXIT_PRECONDITION,
            stdout: Vec::new(),
            stderr: vec![
                "--local-only is strictly forbidden in production; Google Drive mirror + round-trip restore drill is mandatory"
                    .to_owned(),
            ],
        };
    }
    let passphrase = match resolve_passphrase(&loaded) {
        Ok(p) => p,
        Err(e) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![e],
            };
        }
    };
    let kh_path = loaded
        .resolve_known_hosts(None)
        .unwrap_or_else(crate::commands_ops::default_known_hosts);

    let sealed = match build_and_seal_bundle(
        &loaded,
        &kh_path,
        &passphrase,
        &BundleBuildOptions {
            scrypt_work_factor: DEFAULT_SCRYPT_WORK_FACTOR,
            ..BundleBuildOptions::default()
        },
    ) {
        Ok(s) => s,
        Err(e) => return Report::failure(e),
    };

    let local_dir = resolve_local_backup_dir(&loaded);
    if let Err(e) = std::fs::create_dir_all(&local_dir)
        .and_then(|_| set_dir_mode_0700(&local_dir).map_err(std::io::Error::other))
    {
        return Report::failure(format!("prepare {}: {e}", local_dir.display()));
    }
    let bundle_filename = format!("{}.tar.zst.age", sealed.manifest.bundle_id);
    let local_path = local_dir.join(&bundle_filename);
    if let Err(e) = util::write_atomic(&local_path, &sealed.ciphertext, 0o600) {
        return Report::failure(format!("write {}: {e}", local_path.display()));
    }

    let (gdrive_file_id, drill_report) = if args.local_only {
        let rep = match run_bundle_restore_drill(
            &sealed.ciphertext,
            Some(&sealed.bundle_sha256),
            &passphrase,
            Some(&loaded),
        ) {
            Ok(r) => r,
            Err(e) => return Report::failure(format!("local bundle drill failed: {e}")),
        };
        (String::new(), rep)
    } else {
        let folder_id = match loaded
            .config
            .state_backup
            .gdrive
            .folder_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(id) => id.to_owned(),
            None => {
                return Report {
                    exit: EXIT_PRECONDITION,
                    stdout: Vec::new(),
                    stderr: vec![crate::agent_guard::format_input_required(
                        "STATE_BACKUP_GDRIVE_FOLDER_REQUIRED",
                        "state_backup.gdrive.folder_id",
                        "DEPLOY_STATE_GDRIVE_FOLDER_ID is missing",
                        "DEPLOY_STATE_GDRIVE_FOLDER_ID in deploy.env",
                    )],
                };
            }
        };
        let gdrive =
            match GdriveClient::from_config(&loaded.config.state_backup.gdrive, &loaded.secrets) {
                Ok(c) => c,
                Err(e) => {
                    return Report {
                        exit: EXIT_PRECONDITION,
                        stdout: Vec::new(),
                        stderr: vec![e],
                    };
                }
            };
        let mut props = BTreeMap::new();
        props.insert("pgctl_bundle".to_owned(), "1".to_owned());
        props.insert("format_version".to_owned(), "1".to_owned());
        props.insert(
            "deploy_name".to_owned(),
            loaded.config.deployment.name.clone(),
        );
        props.insert(
            "environment".to_owned(),
            loaded.config.deployment.environment.as_str().to_owned(),
        );
        props.insert("git_commit".to_owned(), sealed.manifest.git_commit.clone());

        let uploaded = match block_tokio(gdrive.upload_bundle(
            &folder_id,
            &bundle_filename,
            &sealed.ciphertext,
            &sealed.bundle_sha256,
            &props,
        )) {
            Ok(u) => u,
            Err(e) => return Report::failure(crate::redact::redact_line(&e)),
        };

        let downloaded = match block_tokio(gdrive.download_bundle(&uploaded.id)) {
            Ok(b) => b,
            Err(e) => return Report::failure(crate::redact::redact_line(&e)),
        };

        let rep = match run_bundle_restore_drill(
            &downloaded,
            Some(&sealed.bundle_sha256),
            &passphrase,
            Some(&loaded),
        ) {
            Ok(r) => r,
            Err(e) => return Report::failure(format!("Google Drive round-trip drill failed: {e}")),
        };

        let _ = block_tokio(gdrive.prune_old_bundles(
            &folder_id,
            &loaded.config.deployment.name,
            loaded.config.state_backup.gdrive.retention_count as usize,
            &uploaded.id,
        ));
        (uploaded.id, rep)
    };

    let receipt = StateBackupReceipt {
        format_version: 1,
        bundle_id: sealed.manifest.bundle_id.clone(),
        deployment_name: loaded.config.deployment.name.clone(),
        environment: loaded.config.deployment.environment.as_str().to_owned(),
        drilled_at_unix: util::now_unix(),
        state_fingerprint_sha256: sealed.manifest.state_fingerprint_sha256.clone(),
        bundle_sha256: sealed.bundle_sha256.clone(),
        size_bytes: sealed.ciphertext.len() as u64,
        local_bundle_path: local_path.display().to_string(),
        gdrive_file_id: gdrive_file_id.clone(),
        gdrive_folder_id: loaded
            .config
            .state_backup
            .gdrive
            .folder_id
            .clone()
            .unwrap_or_default(),
        drill_passed: drill_report.passed,
        pki_ca_sha256: drill_report.restored_pki_ca_sha256.clone(),
    };
    if let Err(e) = save_receipt(&loaded, &local_dir, &receipt) {
        return Report::failure(e);
    }
    prune_local_bundles(
        &local_dir,
        loaded.config.state_backup.local_retention_count as usize,
        &sealed.manifest.bundle_id,
    );

    if cli.json {
        Report::ok(vec![serde_json::json!({
            "receipt": receipt,
            "drill": drill_report,
        })
        .to_string()])
    } else {
        Report::ok(vec![
            format!("state bundle sealed: {}", local_path.display()),
            format!("gdrive_file_id={gdrive_file_id}"),
            format!(
                "restore drill PASSED ({} check(s), {} secret(s))",
                drill_report.checks.len(),
                drill_report.restored_secrets_count
            ),
        ])
    }
}

fn run_drill(cli: &Cli, args: &StateDrillArgs) -> Report {
    let loaded = load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()).ok();
    let passphrase = if args.passphrase_stdin {
        match resolve_recovery_passphrase(true) {
            Ok(p) => p,
            Err(e) => return Report::failure(e),
        }
    } else if let Some(l) = loaded.as_ref() {
        match resolve_passphrase(l) {
            Ok(p) => p,
            Err(e) => return Report::failure(e),
        }
    } else {
        match resolve_recovery_passphrase(false) {
            Ok(p) => p,
            Err(e) => return Report::failure(e),
        }
    };

    let ciphertext = if let Some(bundle_path) = &args.bundle {
        match std::fs::read(bundle_path) {
            Ok(b) => b,
            Err(e) => return Report::failure(format!("read {}: {e}", bundle_path.display())),
        }
    } else {
        let Some(l) = loaded.as_ref() else {
            return Report::usage(
                "pass --bundle <PATH> or --env/--file to drill from Google Drive",
            );
        };
        let folder_id = match l
            .config
            .state_backup
            .gdrive
            .folder_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(id) => id.to_owned(),
            None => return Report::failure("DEPLOY_STATE_GDRIVE_FOLDER_ID is not configured"),
        };
        let gdrive = match GdriveClient::from_config(&l.config.state_backup.gdrive, &l.secrets) {
            Ok(c) => c,
            Err(e) => return Report::failure(e),
        };
        let file_id = if let Some(fid) = &args.gdrive_file_id {
            fid.clone()
        } else {
            let list =
                match block_tokio(gdrive.list_bundles(&folder_id, Some(&l.config.deployment.name)))
                {
                    Ok(v) => v,
                    Err(e) => return Report::failure(e),
                };
            let Some(first) = list.into_iter().next() else {
                return Report::failure("no state bundles found in Google Drive folder");
            };
            first.id
        };
        match block_tokio(gdrive.download_bundle(&file_id)) {
            Ok(b) => b.to_vec(),
            Err(e) => return Report::failure(e),
        }
    };

    match run_bundle_restore_drill(&ciphertext, None, &passphrase, loaded.as_ref()) {
        Ok(rep) => {
            if cli.json {
                Report::ok(vec![serde_json::to_string_pretty(&rep).unwrap_or_default()])
            } else {
                Report::ok(vec![format!(
                    "drill PASSED for {} ({} checks, {} secrets)",
                    rep.bundle_id,
                    rep.checks.len(),
                    rep.restored_secrets_count
                )])
            }
        }
        Err(e) => Report::failure(e),
    }
}

fn run_list(cli: &Cli, args: &StateListArgs) -> Report {
    let loaded = load_deployment_source(cli, args.file.as_deref(), args.secrets.as_deref()).ok();
    let folder_id = args.folder_id.clone().or_else(|| {
        loaded
            .as_ref()
            .and_then(|l| l.config.state_backup.gdrive.folder_id.clone())
    });
    let deploy_name = args
        .deploy_name
        .clone()
        .or_else(|| loaded.as_ref().map(|l| l.config.deployment.name.clone()));

    let mut remote_files = Vec::new();
    if let (Some(l), Some(fid)) = (loaded.as_ref(), folder_id.as_deref()) {
        if let Ok(client) = GdriveClient::from_config(&l.config.state_backup.gdrive, &l.secrets) {
            if let Ok(list) = block_tokio(client.list_bundles(fid, deploy_name.as_deref())) {
                remote_files = list.into_iter().take(args.limit).collect();
            }
        }
    }

    if cli.json {
        Report::ok(vec![serde_json::json!({
            "remote": remote_files,
        })
        .to_string()])
    } else if remote_files.is_empty() {
        Report::ok(vec![
            "no remote bundles found (or Google Drive not configured)".to_owned(),
        ])
    } else {
        Report::ok(
            remote_files
                .into_iter()
                .map(|f| {
                    format!(
                        "{}  id={}  size={}  created={}",
                        f.name,
                        f.id,
                        f.size.as_deref().unwrap_or("?"),
                        f.created_time.as_deref().unwrap_or("?")
                    )
                })
                .collect(),
        )
    }
}

fn run_restore(cli: &Cli, args: &StateRestoreArgs) -> Report {
    if !args.from_gdrive && args.bundle.is_none() {
        return Report::usage("specify --from-gdrive or --bundle <PATH>");
    }
    let passphrase = match resolve_recovery_passphrase(args.passphrase_stdin) {
        Ok(p) => p,
        Err(e) => {
            return Report {
                exit: EXIT_PRECONDITION,
                stdout: Vec::new(),
                stderr: vec![e],
            };
        }
    };

    let ciphertext = if let Some(bundle_path) = &args.bundle {
        match std::fs::read(bundle_path) {
            Ok(b) => b,
            Err(e) => return Report::failure(format!("read {}: {e}", bundle_path.display())),
        }
    } else {
        let mut gdrive_cfg = GdriveBackupConfig::default();
        let mut secrets = SecretMap::new();
        if let Some(creds_path) = &args.gdrive_creds {
            match parse_env_file(creds_path) {
                Ok(map) => {
                    for (k, v) in map {
                        secrets.insert(k.to_ascii_uppercase(), v.clone());
                    }
                    if let Some(id) = secrets.get("DEPLOY_STATE_GDRIVE_FOLDER_ID") {
                        gdrive_cfg.folder_id = Some(id.clone());
                    }
                    if let Some(cid) = secrets.get("DEPLOY_STATE_GDRIVE_OAUTH_CLIENT_ID") {
                        gdrive_cfg.oauth_client_id = Some(cid.clone());
                    }
                    if let Some(sa_path) = secrets.get("DEPLOY_STATE_GDRIVE_SERVICE_ACCOUNT_PATH") {
                        gdrive_cfg.service_account_json_path = Some(sa_path.clone());
                    }
                    if let Some(ep) = secrets.get("DEPLOY_STATE_GDRIVE_ENDPOINT_OVERRIDE") {
                        gdrive_cfg.endpoint_override = Some(ep.clone());
                    }
                }
                Err(e) => return Report::failure(format!("read --gdrive-creds: {e}")),
            }
        }
        if let Some(sa) = &args.service_account_path {
            gdrive_cfg.service_account_json_path = Some(sa.display().to_string());
            gdrive_cfg.auth_mode = GdriveAuthMode::ServiceAccount;
        }
        if let Some(fid) = &args.folder_id {
            gdrive_cfg.folder_id = Some(fid.clone());
        }
        let client = match GdriveClient::from_config(&gdrive_cfg, &secrets) {
            Ok(c) => c,
            Err(e) => return Report::failure(e),
        };
        let target_file_id = if let Some(fid) = &args.file_id {
            fid.clone()
        } else if args.latest {
            let Some(folder_id) = gdrive_cfg.folder_id.as_deref() else {
                return Report::usage("--latest requires --folder-id (or DEPLOY_STATE_GDRIVE_FOLDER_ID in --gdrive-creds)");
            };
            let list =
                match block_tokio(client.list_bundles(folder_id, args.deploy_name.as_deref())) {
                    Ok(v) => v,
                    Err(e) => return Report::failure(e),
                };
            let Some(first) = list.into_iter().next() else {
                return Report::failure("no matching state bundles found in Google Drive");
            };
            first.id
        } else {
            return Report::usage("with --from-gdrive, pass --file-id <ID> or --latest");
        };
        match block_tokio(client.download_bundle(&target_file_id)) {
            Ok(b) => b.to_vec(),
            Err(e) => return Report::failure(e),
        }
    };

    // Always run the full 8-point verification in scratch BEFORE writing to `--out-dir`.
    let drill = match run_bundle_restore_drill(&ciphertext, None, &passphrase, None) {
        Ok(r) => r,
        Err(e) => return Report::failure(format!("bundle verification failed: {e}")),
    };

    let tmp_unpack = match tempfile::Builder::new().prefix("pgctl-restore-").tempdir() {
        Ok(d) => d,
        Err(e) => return Report::failure(format!("create temp dir: {e}")),
    };
    let manifest = match open_and_unpack_bundle(&ciphertext, &passphrase, tmp_unpack.path()) {
        Ok(m) => m,
        Err(e) => return Report::failure(e),
    };

    if let Err(e) = std::fs::create_dir_all(&args.out_dir)
        .and_then(|_| set_dir_mode_0700(&args.out_dir).map_err(std::io::Error::other))
    {
        return Report::failure(format!("create {}: {e}", args.out_dir.display()));
    }

    let mut restored_files = Vec::new();

    // Restore source env/toml.
    let src_in_bundle = if args.use_hydrated_env && manifest.is_env_source {
        tmp_unpack.path().join("source/deploy.hydrated.env")
    } else {
        tmp_unpack
            .path()
            .join("source")
            .join(&manifest.source_filename)
    };
    let dest_source = args.out_dir.join(&manifest.source_filename);
    if dest_source.exists() && !args.force {
        return Report::failure(format!(
            "{} already exists; pass --force to overwrite",
            dest_source.display()
        ));
    }
    if let Err(e) = copy_with_mode(&src_in_bundle, &dest_source, 0o600) {
        return Report::failure(e);
    }
    restored_files.push(dest_source.display().to_string());

    // Restore pki/.
    let src_pki = tmp_unpack.path().join("pki");
    if src_pki.is_dir() {
        let dest_pki = args.out_dir.join("pki");
        if let Err(e) = copy_dir_with_modes(&src_pki, &dest_pki, args.force, true) {
            return Report::failure(e);
        }
        restored_files.push(dest_pki.display().to_string());
    }

    // Restore .pgctl-state/<deploy_name>/.
    let src_state = tmp_unpack.path().join("pgctl-state");
    if src_state.is_dir() {
        let safe_name = util::sanitize_component(&manifest.deployment_name);
        let dest_state = args.out_dir.join(".pgctl-state").join(safe_name);
        if let Err(e) = copy_dir_with_modes(&src_state, &dest_state, args.force, false) {
            return Report::failure(e);
        }
        restored_files.push(dest_state.display().to_string());
    }

    // Restore known_hosts.
    let src_kh = tmp_unpack.path().join("ssh/known_hosts");
    if src_kh.is_file() {
        let safe_name = util::sanitize_component(&manifest.deployment_name);
        let dest_kh = args
            .out_dir
            .join(".pgctl-state")
            .join(safe_name)
            .join("known_hosts");
        if let Err(e) = copy_with_mode(&src_kh, &dest_kh, 0o600) {
            return Report::failure(e);
        }
        restored_files.push(dest_kh.display().to_string());
    }

    if cli.json {
        Report::ok(vec![serde_json::json!({
            "ok": true,
            "bundle_id": manifest.bundle_id,
            "git_commit": manifest.git_commit,
            "restored": restored_files,
            "drill": drill,
            "ssh_key_hints": manifest.ssh_key_hints,
        })
        .to_string()])
    } else {
        let mut lines = vec![
            format!(
                "restored bundle {} (commit={})",
                manifest.bundle_id, manifest.git_commit
            ),
            format!("verified {} drill check(s)", drill.checks.len()),
            format!(
                "next: ./deploy/deploy.sh {} --update --dry-run --verbose",
                dest_source.display()
            ),
        ];
        if !manifest.ssh_key_hints.is_empty() {
            lines.push(format!(
                "ensure SSH key(s) exist at: {}",
                manifest.ssh_key_hints.join(", ")
            ));
        }
        Report::ok(lines)
    }
}

fn copy_with_mode(src: &Path, dest: &Path, mode: u32) -> Result<(), String> {
    let bytes = std::fs::read(src).map_err(|e| format!("read {}: {e}", src.display()))?;
    util::write_atomic(dest, &bytes, mode).map_err(|e| format!("write {}: {e}", dest.display()))
}

fn copy_dir_with_modes(src: &Path, dest: &Path, force: bool, is_pki: bool) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("create {}: {e}", dest.display()))?;
    set_dir_mode_0700(dest)?;
    for entry in std::fs::read_dir(src).map_err(|e| format!("read {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| format!("read entry: {e}"))?;
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let target = dest.join(name);
        if target.exists() && !force {
            return Err(format!(
                "{} already exists; pass --force to overwrite",
                target.display()
            ));
        }
        let mode = if is_pki {
            if name.ends_with(".key") {
                0o600
            } else {
                0o644
            }
        } else if name == "secrets.agepub" {
            0o644
        } else {
            0o600
        };
        copy_with_mode(&p, &target, mode)?;
    }
    Ok(())
}
