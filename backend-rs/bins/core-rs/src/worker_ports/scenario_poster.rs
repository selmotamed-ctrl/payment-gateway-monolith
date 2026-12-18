//! Real ledger posting for the reconciliation worker (A14 F1).
//!
//! `pg_workers::lifecycle_workers::ScenarioPoster` hands `SETTLEMENT_SWEEP` and
//! `FEE_VARIANCE_TRUE_UP` postings to the binary. This adapter builds the governance templates with
//! `pg_gov_exec::templates::build_ledger_template` and posts them on the worker's transaction with
//! `pg_ledger::post_entry`:
//!
//! - `rust_decimal::Decimal` only (money rounded to `numeric(18,4)` half away from zero);
//! - stable idempotency references (`settlement:<batch>:<gateway>:<env>:<credential>:<currency>` and
//!   `fee-variance:<attempt>:<run>`) — a replay returns the existing journal entry and writes no
//!   second audit/outbox row;
//! - posting context carries gateway, environment, credential set and currency so
//!   `GATEWAY_CLEARING`/`GATEWAY_FEE_ACCRUAL` accounts resolve in the right scope;
//! - the journal entry, lines, shard balances, daily projection, `ledger.entry_posted` outbox row
//!   and the system audit row commit or roll back together on the caller's transaction.

#![forbid(unsafe_code)]

use async_trait::async_trait;
use pg_gov_exec::templates::{
    build_ledger_template, post_entry, LedgerScenario, PostContext, PostOptions, TemplateInput,
};
use pg_workers::cases::{write_system_audit, SystemAudit};
use pg_workers::lifecycle_workers::{PostingContext, ScenarioPoster};
use pg_workers::runtime::WorkerError;
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

/// Posts reconciliation settlement sweeps and fee-variance true-ups to the general ledger.
#[derive(Debug, Default)]
pub struct LedgerScenarioPoster;

impl LedgerScenarioPoster {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

fn decimal_field(values: &Value, key: &str) -> Result<Option<Decimal>, WorkerError> {
    match values.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => raw.trim().parse::<Decimal>().map(Some).map_err(|_| {
            WorkerError::Failed(format!(
                "LEDGER_SCENARIO_INPUT_INVALID: {key} is not a decimal"
            ))
        }),
        Some(Value::Number(number)) => {
            number
                .to_string()
                .parse::<Decimal>()
                .map(Some)
                .map_err(|_| {
                    WorkerError::Failed(format!(
                        "LEDGER_SCENARIO_INPUT_INVALID: {key} is not a decimal"
                    ))
                })
        }
        Some(_) => Err(WorkerError::Failed(format!(
            "LEDGER_SCENARIO_INPUT_INVALID: {key} must be a decimal string"
        ))),
    }
}

fn parse_uuid(raw: &str, label: &str) -> Result<Uuid, WorkerError> {
    Uuid::parse_str(raw.trim()).map_err(|_| {
        WorkerError::Failed(format!(
            "LEDGER_SCENARIO_CONTEXT_INVALID: {label} is not a UUID"
        ))
    })
}

#[async_trait]
impl ScenarioPoster for LedgerScenarioPoster {
    async fn post_scenario(
        &self,
        conn: &mut PgConnection,
        scenario: &str,
        reference_id: &str,
        values: &Value,
        context: &PostingContext,
    ) -> Result<Option<Uuid>, WorkerError> {
        let scenario = LedgerScenario::parse(scenario).ok_or_else(|| {
            WorkerError::Failed(format!(
                "LEDGER_SCENARIO_UNSUPPORTED: unknown scenario '{scenario}'"
            ))
        })?;
        let reference_id = reference_id.trim();
        if reference_id.is_empty() {
            return Err(WorkerError::Failed(
                "LEDGER_SCENARIO_REFERENCE_REQUIRED: a posting reference is required".to_owned(),
            ));
        }
        let currency = context.currency.trim().to_ascii_uppercase();
        if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return Err(WorkerError::Failed(
                "LEDGER_SCENARIO_CONTEXT_INVALID: currency must be a three-letter code".to_owned(),
            ));
        }
        let gateway_id = parse_uuid(&context.gateway_id, "gatewayId")?;
        let credential_set_id = context
            .credential_set_id
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(|value| parse_uuid(value, "credentialSetId"))
            .transpose()?;
        let env = context
            .env
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);

        let (input, audit_action) = match scenario {
            LedgerScenario::SettlementSweep => {
                let amount = decimal_field(values, "amount")?.ok_or_else(|| {
                    WorkerError::Failed(
                        "LEDGER_SCENARIO_INPUT_INVALID: settlement sweep requires amount"
                            .to_owned(),
                    )
                })?;
                let fee = decimal_field(values, "gatewayFeeAmount")?.unwrap_or(Decimal::ZERO);
                let settled = decimal_field(values, "settledAmount")?.ok_or_else(|| {
                    WorkerError::Failed(
                        "LEDGER_SCENARIO_INPUT_INVALID: settlement sweep requires settledAmount"
                            .to_owned(),
                    )
                })?;
                (
                    TemplateInput {
                        amount,
                        gateway_fee_amount: Some(fee),
                        settled_amount: Some(settled),
                        ..TemplateInput::default()
                    },
                    "SETTLEMENT_SWEEP_POSTED",
                )
            }
            LedgerScenario::FeeVarianceTrueUp => {
                let variance = decimal_field(values, "varianceAmount")?.ok_or_else(|| {
                    WorkerError::Failed(
                        "LEDGER_SCENARIO_INPUT_INVALID: fee variance requires varianceAmount"
                            .to_owned(),
                    )
                })?;
                if variance.is_zero() {
                    return Ok(None);
                }
                // `build_ledger_template` requires a positive `amount`; the signed variance is
                // carried separately as `variance_amount`.
                let amount = if variance.is_sign_negative() {
                    -variance
                } else {
                    variance
                };
                (
                    TemplateInput {
                        amount,
                        variance_amount: Some(variance),
                        ..TemplateInput::default()
                    },
                    "FEE_VARIANCE_TRUE_UP_POSTED",
                )
            }
            other => {
                return Err(WorkerError::Failed(format!(
                    "LEDGER_SCENARIO_UNSUPPORTED: background reconciliation does not post {other}"
                )));
            }
        };

        let mut template = build_ledger_template(scenario, &input, &currency)
            .map_err(|error| WorkerError::Failed(format!("{}: {}", error.code, error.message)))?;
        template.ref_id = reference_id.to_owned();

        let mut post_context = PostContext::new()
            .with_currency(currency.as_str())
            .with_gateway(gateway_id);
        if let Some(env) = env.as_deref() {
            post_context = post_context.with_env(env);
        }
        if let Some(credential_set_id) = credential_set_id {
            post_context = post_context.with_credential_set(credential_set_id);
        }
        let options = PostOptions::new(post_context).with_outbox();
        let posted = post_entry(conn, &template, &options)
            .await
            .map_err(|error| WorkerError::Failed(format!("{}: {error}", error.code())))?;

        if posted.created {
            let audit = SystemAudit::new(
                audit_action,
                "JOURNAL_ENTRY",
                &posted.entry.id.to_string(),
                json!({}),
                json!({
                    "scenario": scenario.as_str(),
                    "referenceId": reference_id,
                    "journalEntryId": posted.entry.id.to_string(),
                    "currency": currency,
                    "gatewayId": gateway_id.to_string(),
                    "env": env,
                    "credentialSetId": credential_set_id.map(|id| id.to_string()),
                    "lineCount": posted.lines.len(),
                }),
            );
            write_system_audit(conn, &audit).await?;
        }
        Ok(Some(posted.entry.id))
    }
}
