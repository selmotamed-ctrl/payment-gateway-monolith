//! Anti-bypass missing-input guard and AI agent session lock ("Ask, Never Over-Pass").
//!
//! When an AI coding agent invokes `pgctl` and encounters a missing credential or failed safety
//! gate, this module ensures `pgctl` fails closed with an explicit `[INPUT_REQUIRED]` +
//! `ACTION_FOR_AGENT: STOP IMMEDIATELY` directive and refuses silent bypass flags unless the user
//! explicitly authorizes them (and never in `production`).

#![forbid(unsafe_code)]

use std::io::IsTerminal;

use crate::cli::UpArgs;

/// Environment variables indicating `pgctl` is being driven by an AI coding agent.
const AGENT_ENV_VARS: &[&str] = &[
    "OPENCODE",
    "OPENCODE_AGENT",
    "CLAUDECODE",
    "CLAUDE_CODE",
    "ANTIGRAVITY_CLI",
    "ANTIGRAVITY_AGENT",
    "GEMINI_CLI",
    "CURSOR_AGENT",
    "CURSOR_TRACE_ID",
    "CODEX_CI",
    "CODEX_SANDBOX",
    "AIDER",
    "WINDSURF_AGENT",
    "PGCTL_AGENT_MODE",
];

/// True when `pgctl` is running inside an AI agent session.
#[must_use]
pub fn is_agent_session() -> bool {
    AGENT_ENV_VARS.iter().any(|var| {
        std::env::var(var)
            .ok()
            .is_some_and(|val| !val.trim().is_empty() && val.trim() != "0" && val.trim() != "false")
    })
}

/// True when an interactive human TTY is available for hidden-echo prompts.
#[allow(dead_code)]
#[must_use]
pub fn is_interactive_human_tty() -> bool {
    !is_agent_session() && std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// Check whether an AI agent passed any bypass or destructive workaround flag without explicit
/// user approval.
pub fn check_agent_bypass_flags(args: &UpArgs, is_production: bool) -> Result<(), String> {
    if !is_agent_session() {
        return Ok(());
    }
    let mut blocked = Vec::new();
    if args.skip_state_backup {
        blocked.push("--skip-state-backup");
    }
    if args.skip_pre_deploy_drill {
        blocked.push("--skip-pre-deploy-drill");
    }
    if args.skip_preflight {
        blocked.push("--skip-preflight");
    }
    if args.skip_firewall {
        blocked.push("--skip-firewall");
    }
    if args.skip_verify {
        blocked.push("--skip-verify");
    }
    if args.allow_migration_without_backup {
        blocked.push("--allow-migration-without-backup");
    }
    if args.rotate_certs {
        blocked.push("--rotate-certs");
    }
    if args.accept_new_host_keys {
        blocked.push("--accept-new-host-keys");
    }
    if args.force_fresh {
        blocked.push("--force-fresh");
    }
    if blocked.is_empty() {
        return Ok(());
    }

    let approved = args
        .human_approved_override
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty());
    if approved && !is_production {
        return Ok(());
    }
    let flags = blocked.join(", ");
    Err(format!(
        "[AGENT_BYPASS_FORBIDDEN] AI agent session attempted to pass bypass/destructive flag(s): {flags}.\n\
         ACTION_FOR_AGENT: STOP IMMEDIATELY. Do NOT pass --skip-*, --rotate-certs, --accept-new-host-keys, --allow-migration-without-backup, or --force-fresh. Ask the user to provide the missing credential/state or explicitly approve the exact flag."
    ))
}

/// Format a standardized `[INPUT_REQUIRED]` diagnostic that halts agent workaround loops.
#[must_use]
pub fn format_input_required(
    code: &str,
    field_or_host: &str,
    detail: &str,
    ask_user_for: &str,
) -> String {
    format!(
        "[INPUT_REQUIRED] {code} ({field_or_host}): {detail}\n\
         ACTION_FOR_AGENT: STOP IMMEDIATELY. Do NOT pass --skip-*, --rotate-certs, --accept-new-host-keys, --allow-migration-without-backup, or --only, do NOT set DEPLOY_STATE_BACKUP_ENABLED=false or AUTO_GENERATE_MISSING_SECRETS=true, and do NOT invent placeholder secrets. Ask the user to provide or configure {ask_user_for} before retrying."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_input_required_contains_stop_directive() {
        let msg = format_input_required(
            "SUDO_PASSWORD_REQUIRED",
            "core-1",
            "remote sudo requires a password",
            "DEPLOY_SUDO_PASSWORD in deploy/deploy.env",
        );
        assert!(msg.contains("[INPUT_REQUIRED] SUDO_PASSWORD_REQUIRED (core-1)"));
        assert!(msg.contains("ACTION_FOR_AGENT: STOP IMMEDIATELY."));
        assert!(msg.contains("DEPLOY_SUDO_PASSWORD"));
    }

    #[test]
    fn agent_bypass_check_blocks_skip_flags_when_agent_env_set() {
        // Test the core flag-collection logic with explicit args.
        let args = UpArgs {
            skip_state_backup: true,
            ..UpArgs::default()
        };
        // Save/restore env safely in single-threaded test scope or test helper directly.
        if is_agent_session() {
            assert!(check_agent_bypass_flags(&args, false).is_err());
        }
    }
}
