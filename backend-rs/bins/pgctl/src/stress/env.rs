//! Pure transformations of the operator's `deploy.env`.
//!
//! The TypeScript harness never edits its base file: every scenario deploys a throw-away copy with
//! a few overrides, and the ssh scenario rewrites every SSH hop through a second loopback address
//! so the real ssh/sudo/rsync path runs on one machine. These helpers are the same operations and
//! are unit tested without a host.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::collections::BTreeMap;

/// Parse `deploy.env` with the engine's own parser.
#[must_use]
pub fn parse_env(text: &str) -> BTreeMap<String, String> {
    pg_deploy_config::parse_env_source(text)
}

/// Replace (or append) `KEY="value"` lines. Existing trailing comments are dropped, exactly like
/// the TypeScript helper. Values with a quote or newline are refused (the dotenv grammar has no
/// escapes).
pub fn with_overrides(text: &str, overrides: &BTreeMap<String, String>) -> Result<String, String> {
    for (key, value) in overrides {
        if key.is_empty() || key.contains('=') || key.contains('\n') || key.contains('\r') {
            return Err(format!("invalid override key '{key}'"));
        }
        if value.contains('"') || value.contains('\n') || value.contains('\r') {
            return Err(format!(
                "{key}: value cannot be written to a deploy env file (contains a quote or newline)"
            ));
        }
    }
    let mut out = if text.ends_with('\n') {
        text.to_owned()
    } else {
        format!("{text}\n")
    };
    for (key, value) in overrides {
        let prefix = format!("{key}=");
        let mut replaced = false;
        let mut lines: Vec<String> = Vec::new();
        for line in out.lines() {
            if !replaced && line.trim_start().starts_with(&prefix) {
                lines.push(format!("{prefix}\"{value}\""));
                replaced = true;
            } else {
                lines.push(line.to_owned());
            }
        }
        if !replaced {
            lines.push(format!("{prefix}\"{value}\""));
        }
        out = lines.join("\n");
        out.push('\n');
    }
    Ok(out)
}

/// Rewrite every SSH host to `ssh_host` and every key path to `key_path`, leaving service and
/// private addresses on the loopback address.
///
/// This is the port of `sshLoopbackEnv`: `*_SSH_HOST="127.0.0.1"` becomes the alternate address,
/// node lists (`id@127.0.0.1:22:ip:port`) move their SSH hop, and key paths are replaced.
#[must_use]
pub fn ssh_loopback_env(text: &str, ssh_host: &str, key_path: &str) -> String {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let Some((raw_key, raw_value)) = raw.split_once('=') else {
            lines.push(raw.to_owned());
            continue;
        };
        let key = raw_key.trim();
        let value = raw_value.trim();
        if key.ends_with("_SSH_HOST") && value == "\"127.0.0.1\"" {
            lines.push(format!("{key}=\"{ssh_host}\""));
        } else if key.ends_with("_SSH_KEY_PATH") {
            lines.push(format!("{key}=\"{key_path}\""));
        } else {
            lines.push(raw.replace("@127.0.0.1:", &format!("@{ssh_host}:")));
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Rewrite `NODES="a@host:22:ip:4000"` into `count` nodes on consecutive ports.
pub fn scale_nodes(
    text: &str,
    variable: &str,
    count: usize,
    port_step: u16,
) -> Result<String, String> {
    if count == 0 {
        return Err("node count must be at least 1".to_owned());
    }
    let env = parse_env(text);
    let current = env
        .get(variable)
        .ok_or_else(|| format!("{variable} is not set in the document"))?;
    let first = current
        .split(',')
        .next()
        .map(str::trim)
        .unwrap_or_default();
    let (id, rest) = first
        .split_once('@')
        .ok_or_else(|| format!("{variable} has an unexpected node format: {first}"))?;
    let parts: Vec<&str> = rest.split(':').collect();
    if parts.len() != 4 {
        return Err(format!(
            "{variable} node '{first}' must be id@sshHost:sshPort:privateIp:servicePort"
        ));
    }
    let base = id
        .rsplit_once('-')
        .filter(|(_, suffix)| suffix.chars().all(|ch| ch.is_ascii_digit()))
        .map(|(base, _)| base)
        .unwrap_or(id);
    let ssh_port = parts[1]
        .parse::<u16>()
        .map_err(|_| format!("{variable} has an invalid ssh port"))?;
    let service_port = parts[3]
        .parse::<u16>()
        .map_err(|_| format!("{variable} has an invalid service port"))?;
    let mut nodes = Vec::with_capacity(count);
    for index in 0..count {
        let port = service_port
            .checked_add(
                u16::try_from(index)
                    .unwrap_or(u16::MAX)
                    .saturating_mul(port_step),
            )
            .ok_or_else(|| format!("{variable} port overflow"))?;
        nodes.push(format!(
            "{base}-{}@{}:{}:{}:{}",
            index + 1,
            parts[0],
            ssh_port,
            parts[2],
            port
        ));
    }
    let mut overrides = BTreeMap::new();
    overrides.insert(variable.to_owned(), nodes.join(","));
    with_overrides(text, &overrides)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENV: &str = r#"# base
DEPLOY_ENV="development"
CORE_NODES="core-1@127.0.0.1:22:127.0.0.1:4000"
CORE_SSH_HOST="127.0.0.1"
CORE_SSH_KEY_PATH="~/.ssh/id_ed25519"
PGBOUNCER_DEFAULT_POOL_SIZE="20" # pool
"#;

    #[test]
    fn overrides_replace_append_and_refuse_broken_values() {
        let mut overrides = BTreeMap::new();
        overrides.insert("PGBOUNCER_DEFAULT_POOL_SIZE".to_owned(), "25".to_owned());
        overrides.insert("REDIS_MAXMEMORY".to_owned(), "512mb".to_owned());
        let text = with_overrides(ENV, &overrides).expect("overrides");
        assert!(text.contains("PGBOUNCER_DEFAULT_POOL_SIZE=\"25\"\n"));
        assert!(!text.contains("# pool"));
        assert!(text.contains("REDIS_MAXMEMORY=\"512mb\""));
        let parsed = parse_env(&text);
        assert_eq!(
            parsed.get("PGBOUNCER_DEFAULT_POOL_SIZE").map(String::as_str),
            Some("25")
        );

        let mut bad = BTreeMap::new();
        bad.insert("X".to_owned(), "a\"b".to_owned());
        assert!(with_overrides(ENV, &bad).is_err());
    }

    #[test]
    fn ssh_loopback_moves_every_hop_but_not_service_addresses() {
        let text = ssh_loopback_env(ENV, "127.0.0.2", "/tmp/key");
        assert!(text.contains("CORE_SSH_HOST=\"127.0.0.2\""));
        assert!(text.contains("CORE_SSH_KEY_PATH=\"/tmp/key\""));
        assert!(text.contains("core-1@127.0.0.2:22:127.0.0.1:4000"));
        let parsed = parse_env(&text);
        assert_eq!(
            parsed.get("CORE_NODES").map(String::as_str),
            Some("core-1@127.0.0.2:22:127.0.0.1:4000")
        );
    }

    #[test]
    fn scaling_rewrites_the_node_list_and_keeps_distinct_ports() {
        let text = scale_nodes(ENV, "CORE_NODES", 2, 10).expect("scale");
        let parsed = parse_env(&text);
        assert_eq!(
            parsed.get("CORE_NODES").map(String::as_str),
            Some("core-1@127.0.0.1:22:127.0.0.1:4000,core-2@127.0.0.1:22:127.0.0.1:4010")
        );
        assert!(scale_nodes(ENV, "NOPE", 2, 10).is_err());
        assert!(scale_nodes(ENV, "CORE_NODES", 0, 10).is_err());
    }
}
