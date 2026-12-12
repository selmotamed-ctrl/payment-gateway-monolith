//! Safety gates for the stress harness.
//!
//! The TypeScript harness relies on `loadDeployConfig` for the production fail-safe
//! (`DEPLOY_ENV` unset means production) and on `--destructive` for the one scenario that drops
//! databases. This port keeps both and adds an explicit confirmation token plus the exact
//! database name, so a stray `--destructive` cannot destroy the wrong environment.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::collections::BTreeMap;

/// A guard request. Everything is passed in, so the decision is pure and testable.
#[derive(Debug, Clone)]
pub struct GuardRequest<'a> {
    /// Scenario id.
    pub scenario: &'a str,
    /// True when the scenario itself is destructive.
    pub destructive_scenario: bool,
    /// The operator passed `--destructive`.
    pub destructive_flag: bool,
    /// Parsed `deploy.env`.
    pub deploy_env: &'a BTreeMap<String, String>,
    /// The operator's process environment (confirmation tokens live here, never in `deploy.env`).
    pub operator_env: &'a BTreeMap<String, String>,
}

/// What the guard allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardOutcome {
    /// Resolved `DEPLOY_ENV` (`development`, `staging` or `test`).
    pub environment: String,
    /// The exact database the scenario is allowed to touch (empty for non-destructive runs).
    pub database: String,
}

/// Check the environment and the destructive confirmations.
///
/// Returns a human message on refusal. The message names the missing token but never a value.
pub fn check(request: &GuardRequest<'_>) -> Result<GuardOutcome, String> {
    let raw = request
        .deploy_env
        .get("DEPLOY_ENV")
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "production".to_owned());
    let environment = match raw.as_str() {
        "development" | "staging" | "test" => raw.clone(),
        "production" => {
            return Err(
                "DEPLOY_ENV is \"production\" (also the fail-safe when unset); the stress harness never touches a production deployment - set DEPLOY_ENV=development|staging|test in the document"
                    .to_owned(),
            )
        }
        other => {
            return Err(format!(
                "DEPLOY_ENV '{other}' is not one of development|staging|test|production; refusing because an unknown value fails safe"
            ))
        }
    };
    let database = request
        .deploy_env
        .get("PG_DB_NAME")
        .map(|value| value.trim().to_owned())
        .unwrap_or_default();

    if !request.destructive_scenario {
        return Ok(GuardOutcome {
            environment,
            database,
        });
    }

    if !request.destructive_flag {
        return Err(format!(
            "scenario '{}' drops databases and needs --destructive",
            request.scenario
        ));
    }
    let confirm = request
        .operator_env
        .get("PGCTL_STRESS_CONFIRM")
        .map(|value| value.trim())
        .unwrap_or("");
    if confirm != request.scenario {
        return Err(format!(
            "scenario '{}' also needs PGCTL_STRESS_CONFIRM={} (the confirmation token)",
            request.scenario, request.scenario
        ));
    }
    if database.is_empty() {
        return Err(
            "the destructive scenario needs PG_DB_NAME in the document so the database can be named explicitly"
                .to_owned(),
        );
    }
    let allowed = request
        .operator_env
        .get("PGCTL_STRESS_ALLOW_DB")
        .map(|value| value.trim())
        .unwrap_or("");
    if allowed != database {
        return Err(format!(
            "the destructive scenario drops '{database}'; set PGCTL_STRESS_ALLOW_DB={database} to confirm the exact database"
        ));
    }
    Ok(GuardOutcome {
        environment,
        database,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deploy_env(environment: Option<&str>) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        if let Some(value) = environment {
            map.insert("DEPLOY_ENV".to_owned(), value.to_owned());
        }
        map.insert("PG_DB_NAME".to_owned(), "payment_gateway_prod".to_owned());
        map
    }

    fn operator(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn request<'a>(
        env: &'a BTreeMap<String, String>,
        operator_env: &'a BTreeMap<String, String>,
        destructive: bool,
        flag: bool,
    ) -> GuardRequest<'a> {
        GuardRequest {
            scenario: "fresh-database-stress-seed",
            destructive_scenario: destructive,
            destructive_flag: flag,
            deploy_env: env,
            operator_env,
        }
    }

    #[test]
    fn development_passes_a_non_destructive_scenario() {
        let env = deploy_env(Some("development"));
        let operator_env = operator(&[]);
        let outcome = check(&request(&env, &operator_env, false, false)).expect("allowed");
        assert_eq!(outcome.environment, "development");
    }

    #[test]
    fn production_and_unset_are_refused() {
        let operator_env = operator(&[]);
        for value in [Some("production"), None] {
            let env = deploy_env(value);
            let error = check(&request(&env, &operator_env, false, false)).expect_err("refused");
            assert!(error.contains("production"), "{error}");
        }
    }

    #[test]
    fn an_unknown_environment_fails_safe() {
        let env = deploy_env(Some("qa"));
        let operator_env = operator(&[]);
        let error = check(&request(&env, &operator_env, false, false)).expect_err("refused");
        assert!(error.contains("fails safe"), "{error}");
    }

    #[test]
    fn destructive_needs_all_three_confirmations() {
        let env = deploy_env(Some("development"));
        let empty = operator(&[]);
        let error = check(&request(&env, &empty, true, false)).expect_err("flag");
        assert!(error.contains("--destructive"), "{error}");

        let error = check(&request(&env, &empty, true, true)).expect_err("token");
        assert!(error.contains("PGCTL_STRESS_CONFIRM"), "{error}");

        let token = operator(&[("PGCTL_STRESS_CONFIRM", "fresh-database-stress-seed")]);
        let error = check(&request(&env, &token, true, true)).expect_err("database");
        assert!(error.contains("PGCTL_STRESS_ALLOW_DB"), "{error}");

        let wrong = operator(&[
            ("PGCTL_STRESS_CONFIRM", "fresh-database-stress-seed"),
            ("PGCTL_STRESS_ALLOW_DB", "payment_gateway_live"),
        ]);
        let error = check(&request(&env, &wrong, true, true)).expect_err("wrong db");
        assert!(error.contains("payment_gateway_prod"), "{error}");

        let correct = operator(&[
            ("PGCTL_STRESS_CONFIRM", "fresh-database-stress-seed"),
            ("PGCTL_STRESS_ALLOW_DB", "payment_gateway_prod"),
        ]);
        let outcome = check(&request(&env, &correct, true, true)).expect("allowed");
        assert_eq!(outcome.database, "payment_gateway_prod");
    }

    #[test]
    fn a_destructive_flag_does_not_bypass_the_token() {
        let env = deploy_env(Some("development"));
        let operator_env = operator(&[("PGCTL_STRESS_CONFIRM", "noop-redeploy")]);
        let error = check(&request(&env, &operator_env, true, true)).expect_err("token");
        assert!(error.contains("fresh-database-stress-seed"), "{error}");
    }
}
