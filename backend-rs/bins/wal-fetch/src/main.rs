//! `wal-fetch` binary: `wal-fetch <target> <file> <dest>`.
//!
//! See [`fetch`] for the restore_command contract. This file only parses arguments, maps outcomes
//! to exit codes and writes diagnostics to stderr.
//!
//! This is the **standalone** helper: it reads plaintext WAL from a directory or an `s3://` prefix.
//! The pg-native encrypted repository (`wal/<target>/<file>.zst.enc`) is replayed by
//! `backup-daemon-rs wal-fetch <postgres_core|audit_db> %f %p`; the argument lists are not
//! interchangeable, and the deploy plan sets `WAL_FETCH_BIN` to the daemon binary for that reason.

#![forbid(unsafe_code)]

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod fetch;
mod s3;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;

use fetch::{parse_target, success_line, FetchError, FetchOutcome, Target};

/// Fetch one WAL segment from the archive (PostgreSQL `restore_command`).
#[derive(Debug, Parser)]
#[command(
    name = "wal-fetch",
    version,
    about = "Fetch a plaintext WAL segment from a directory or s3:// archive (restore_command compatible)"
)]
struct Cli {
    /// Archive target: a directory, a file:// URL, or s3://bucket/prefix.
    target: String,
    /// Segment file name (PostgreSQL %f).
    file: String,
    /// Destination path (PostgreSQL %p).
    #[arg(value_name = "DEST")]
    dest: Option<PathBuf>,
    /// Destination path (alternative to the positional argument).
    #[arg(long = "destination", value_name = "PATH")]
    destination: Option<PathBuf>,
    /// Suppress the SHA-256 success line (PostgreSQL ignores stdout either way).
    #[arg(long, short, env = "WAL_FETCH_QUIET")]
    quiet: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let Some(destination) = cli.destination.clone().or_else(|| cli.dest.clone()) else {
        eprintln!("wal-fetch: usage: wal-fetch <target> <file> <destination>");
        return ExitCode::from(fetch::EXIT_CONFIG);
    };
    match run(&cli, &destination) {
        Ok(outcome) => {
            if !cli.quiet {
                eprintln!("{}", success_line(&outcome));
            }
            ExitCode::from(fetch::EXIT_OK)
        }
        Err(error) => {
            eprintln!("wal-fetch: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}

fn run(cli: &Cli, destination: &Path) -> Result<FetchOutcome, FetchError> {
    match parse_target(&cli.target)? {
        Target::Local(directory) => fetch::fetch_local(&directory, &cli.file, destination),
        Target::S3(target) => {
            let config = s3::S3Config::from_env()?;
            s3::fetch_s3(&config, &target, &cli.file, destination)
        }
        Target::Unsupported(url) => Err(FetchError::UnsupportedTarget(url)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let unique = format!(
            "wal-fetch-main-{}-{}-{label}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn the_cli_parses_the_postgres_contract() {
        let cli = Cli::try_parse_from([
            "wal-fetch",
            "/var/lib/pg-backup/repo/wal",
            "000000010000000000000001",
            "/var/lib/postgresql/18/main/pg_wal/000000010000000000000001",
        ])
        .expect("parses");
        assert_eq!(cli.file, "000000010000000000000001");
        assert!(cli.dest.is_some());
        assert!(cli.destination.is_none());
        assert!(!cli.quiet);
        let cli =
            Cli::try_parse_from(["wal-fetch", "-q", "file:///wal", "x", "y"]).expect("parses");
        assert!(cli.quiet);
        let cli = Cli::try_parse_from([
            "wal-fetch",
            "s3://bucket/prefix",
            "000000010000000000000001",
            "--destination",
            "/tmp/segment",
        ])
        .expect("parses");
        assert!(cli.dest.is_none());
        assert_eq!(cli.destination, Some(PathBuf::from("/tmp/segment")));
    }

    #[test]
    fn the_run_path_uses_the_destination_flag_and_stays_local() {
        let dir = temp_dir("run");
        let archive = dir.join("wal");
        std::fs::create_dir_all(&archive).expect("archive");
        std::fs::write(archive.join("00000002.history"), b"wal").expect("segment");
        let destination = dir.join("restored");
        let cli = Cli {
            target: archive.display().to_string(),
            file: "00000002.history".to_owned(),
            dest: None,
            destination: Some(destination.clone()),
            quiet: true,
        };
        let outcome = run(&cli, &destination).expect("fetched");
        assert_eq!(outcome.bytes, 3);
        assert_eq!(std::fs::read(&destination).expect("read"), b"wal");
    }

    #[test]
    fn an_unsupported_target_keeps_exit_code_three() {
        let destination = PathBuf::from("/tmp/segment");
        let cli = Cli {
            target: "https://example.invalid/wal".to_owned(),
            file: "00000002.history".to_owned(),
            dest: Some(destination.clone()),
            destination: None,
            quiet: true,
        };
        let error = run(&cli, &destination).expect_err("unsupported");
        assert_eq!(error.exit_code(), fetch::EXIT_PRECONDITION);
    }
}
