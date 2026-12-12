//! The data sections of the provisional CBL report catalogue (AUTO-16, plan §6.2).
//!
//! Port of `core-back/engine/workers/regulatory/payloads.ts`. Every query is read-only, aggregates
//! one half-open period `[start, end)` on an indexed `created_at`/`opened_at`/`requested_at`
//! column, and returns plain JSON. The sections the platform cannot fill from its own data are
//! listed in `pending`, so the person completing a draft sees what is still theirs to add; nothing
//! is invented and no suspicious-activity content is ever included (a count only).
//!
//! Money is summed as `rust_decimal::Decimal` and rendered with four decimals; no floating-point
//! type is used.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Row};

use crate::runtime::WorkerError;

use super::common::fixed4;

/// The half-open reporting period `[start, end)` in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodRange {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// What one builder produced.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportPayloadBody {
    pub sections: Value,
    pub pending: Vec<String>,
}

impl ReportPayloadBody {
    fn new(sections: Value, pending: Vec<&str>) -> Self {
        Self {
            sections,
            pending: pending.into_iter().map(str::to_owned).collect(),
        }
    }
}

fn decimal(value: Option<&str>) -> Decimal {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse::<Decimal>().ok())
        .unwrap_or(Decimal::ZERO)
}

fn rate(part: i64, whole: i64) -> String {
    if whole == 0 {
        return "0.0000".to_owned();
    }
    let value = Decimal::from(part) / Decimal::from(whole);
    fixed4(value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero))
}

fn count_value(count: i64, amount: Option<String>, currency: Option<String>) -> Value {
    let mut object = Map::new();
    object.insert("count".to_owned(), json!(count));
    if let Some(amount) = amount {
        object.insert("amount".to_owned(), json!(amount));
    }
    if let Some(currency) = currency {
        object.insert("currency".to_owned(), json!(currency));
    }
    Value::Object(object)
}

/// `asCounts`: `<key>` or `<key>::<currency>` → `{count, amount?, currency?}`.
fn as_counts(
    rows: &[sqlx::postgres::PgRow],
    key_column: &str,
) -> Result<Map<String, Value>, WorkerError> {
    let mut output = Map::new();
    for row in rows {
        let key: String = row
            .try_get(key_column)
            .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
        let currency: Option<String> = row
            .try_get::<Option<String>, _>("currency")
            .ok()
            .flatten()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let object_key = match &currency {
            Some(currency) => format!("{key}::{currency}"),
            None => key,
        };
        let count: i32 = row
            .try_get("n")
            .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
        let amount: Option<String> = row.try_get::<Option<String>, _>("amount").ok().flatten();
        output.insert(object_key, count_value(i64::from(count), amount, currency));
    }
    Ok(output)
}

fn numeric_text(value: &str) -> String {
    fixed4(decimal(Some(value)))
}

/// `PSP-M`: the monthly payment-service return.
pub async fn build_monthly_payment_return(
    conn: &mut PgConnection,
    range: PeriodRange,
) -> Result<ReportPayloadBody, WorkerError> {
    let start = range.start.naive_utc();
    let end = range.end.naive_utc();
    let attempts = sqlx::query(
        "SELECT r.code AS rail, a.currency, a.status::text AS status, count(*)::int AS n,
                coalesce(sum(a.requested_amount), 0)::text AS amount
           FROM payment_attempts a JOIN rails r ON r.id = a.rail_id
          WHERE a.created_at >= $1 AND a.created_at < $2 AND a.env = 'LIVE'
          GROUP BY r.code, a.currency, a.status ORDER BY r.code, a.currency, a.status",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    #[derive(Default)]
    struct RailAgg {
        rail: String,
        currency: String,
        total: i64,
        succeeded: i64,
        failed: i64,
        unknown: i64,
        value_succeeded: Decimal,
        statuses: BTreeMap<String, i64>,
    }
    let mut order: Vec<String> = Vec::new();
    let mut by_rail: BTreeMap<String, RailAgg> = BTreeMap::new();
    for row in &attempts {
        let rail: String = row
            .try_get("rail")
            .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
        let currency: String = row
            .try_get("currency")
            .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
        let status: String = row
            .try_get("status")
            .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
        let count: i32 = row
            .try_get("n")
            .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
        let amount: String = row
            .try_get("amount")
            .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
        let key = format!("{rail}/{currency}");
        if !by_rail.contains_key(&key) {
            order.push(key.clone());
            by_rail.insert(
                key.clone(),
                RailAgg {
                    rail: rail.clone(),
                    currency: currency.clone(),
                    ..RailAgg::default()
                },
            );
        }
        let Some(entry) = by_rail.get_mut(&key) else {
            continue;
        };
        entry.total += i64::from(count);
        entry.statuses.insert(status.clone(), i64::from(count));
        if status == "SUCCEEDED" {
            entry.succeeded += i64::from(count);
            entry.value_succeeded += decimal(Some(amount.as_str()));
        }
        if status == "FAILED" {
            entry.failed += i64::from(count);
        }
        if status == "UNKNOWN" {
            entry.unknown += i64::from(count);
        }
    }
    let rails: Vec<Value> = order
        .iter()
        .filter_map(|key| by_rail.get(key))
        .map(|entry| {
            json!({
                "rail": entry.rail,
                "currency": entry.currency,
                "attempts": entry.total,
                "succeeded": entry.succeeded,
                "failed": entry.failed,
                "unknown": entry.unknown,
                "successRate": rate(entry.succeeded, entry.total),
                "failureRate": rate(entry.failed, entry.total),
                "unknownRate": rate(entry.unknown, entry.total),
                "valueSucceeded": fixed4(entry.value_succeeded),
                "statuses": entry.statuses,
            })
        })
        .collect();
    let refunds = sqlx::query(
        "SELECT ca.state::text AS state, ga.currency, count(*)::int AS n,
                coalesce(sum(ca.amount), 0)::text AS amount
           FROM adjustments ca LEFT JOIN gl_accounts ga ON ga.id = ca.target_gl_account_id
          WHERE ca.type = 'REFUND' AND ca.created_at >= $1 AND ca.created_at < $2
          GROUP BY ca.state, ga.currency",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let disputes_opened = sqlx::query(
        "SELECT d.status::text AS status, d.currency, count(*)::int AS n,
                coalesce(sum(d.amount), 0)::text AS amount
           FROM disputes d WHERE d.opened_at >= $1 AND d.opened_at < $2
          GROUP BY d.status, d.currency",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let disputes_decided = sqlx::query(
        "SELECT d.status::text AS status, d.currency, count(*)::int AS n,
                coalesce(sum(d.amount), 0)::text AS amount
           FROM disputes d WHERE d.outcome_at >= $1 AND d.outcome_at < $2
          GROUP BY d.status, d.currency",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let cashouts = sqlx::query(
        "SELECT c.state::text AS state, w.currency, count(*)::int AS n,
                coalesce(sum(c.amount), 0)::text AS amount
           FROM cashout_requests c JOIN wallets w ON w.id = c.wallet_id
          WHERE c.created_at >= $1 AND c.created_at < $2
          GROUP BY c.state, w.currency",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let merchants_now = sqlx::query(
        "SELECT status::text AS status, count(*)::int AS n FROM merchants GROUP BY status",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let onboarded: i32 = sqlx::query_scalar(
        "SELECT count(*)::int FROM merchants WHERE created_at >= $1 AND created_at < $2",
    )
    .bind(start)
    .bind(end)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let funds = sqlx::query(
        "SELECT a.account_type::text AS account_type, a.currency,
                coalesce(sum(s.current_balance), 0)::text AS balance
           FROM gl_accounts a JOIN gl_account_shards s ON s.gl_account_id = a.id
          WHERE a.account_type IN ('MERCHANT_WALLET', 'TREASURY', 'GATEWAY_CLEARING',
                                    'CHARGEBACK_RESERVE', 'AML_HOLD')
          GROUP BY a.account_type, a.currency ORDER BY a.account_type, a.currency",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let funds_position: Vec<Value> = funds
        .iter()
        .map(|row| {
            Ok::<_, WorkerError>(json!({
                "accountType": row.try_get::<String, _>("account_type")
                    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?,
                "currency": row.try_get::<String, _>("currency")
                    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?,
                "balance": numeric_text(&row.try_get::<String, _>("balance")
                    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?),
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let sections = json!({
        "paymentsByRail": rails,
        "refunds": as_counts(&refunds, "state")?,
        "disputesOpened": as_counts(&disputes_opened, "status")?,
        "disputesDecided": as_counts(&disputes_decided, "status")?,
        "cashouts": as_counts(&cashouts, "state")?,
        "merchants": {
            "byStatusAtGeneration": as_counts(&merchants_now, "status")?,
            "onboardedInPeriod": onboarded,
        },
        "fundsPositionAtGeneration": funds_position,
    });
    Ok(ReportPayloadBody::new(
        sections,
        vec!["serviceAvailabilityAndIncidents"],
    ))
}

/// `AML-Q`: the quarterly AML return (counts only; a suspicious-activity report's content is never
/// part of a periodic return).
pub async fn build_quarterly_aml_return(
    conn: &mut PgConnection,
    range: PeriodRange,
) -> Result<ReportPayloadBody, WorkerError> {
    let start = range.start.naive_utc();
    let end = range.end.naive_utc();
    let screenings = sqlx::query(
        "SELECT result::text AS result, count(*)::int AS n FROM aml_screenings
          WHERE requested_at >= $1 AND requested_at < $2 GROUP BY result",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let cases_opened = sqlx::query(
        "SELECT status::text AS status, count(*)::int AS n FROM aml_cases
          WHERE created_at >= $1 AND created_at < $2 GROUP BY status",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let cases_overdue: i32 = sqlx::query_scalar(
        "SELECT count(*)::int FROM aml_cases
          WHERE sla_due_at < $1 AND status IN ('OPEN', 'IN_REVIEW', 'PENDING_CHECKER')",
    )
    .bind(end)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let reports_filed = sqlx::query(
        "SELECT report_type::text AS report_type, count(*)::int AS n FROM regulatory_reports
          WHERE report_type = 'SUSPICIOUS_ACTIVITY'
            AND status IN ('SUBMITTED', 'ACKNOWLEDGED', 'REJECTED_BY_AUTHORITY')
            AND submitted_at >= $1 AND submitted_at < $2
          GROUP BY report_type",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let kyb = sqlx::query(
        "SELECT kyb_status::text AS kyb_status, count(*)::int AS n FROM merchants GROUP BY kyb_status",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let reverifications: i32 = sqlx::query_scalar(
        "SELECT count(*)::int FROM kyb_revalidation_requests
          WHERE created_at >= $1 AND created_at < $2",
    )
    .bind(start)
    .bind(end)
    .fetch_one(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let reports = as_counts(&reports_filed, "report_type")?;
    let suspicious = reports
        .get("SUSPICIOUS_ACTIVITY")
        .and_then(|value| value.get("count"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let sections = json!({
        "screenings": as_counts(&screenings, "result")?,
        "amlCasesOpenedByCurrentStatus": as_counts(&cases_opened, "status")?,
        "amlCasesOverdueAtPeriodEnd": cases_overdue,
        "suspiciousActivityReportsFiled": suspicious,
        "kybStatusDistributionAtGeneration": as_counts(&kyb, "kyb_status")?,
        "kybReverificationsRequested": reverifications,
    });
    Ok(ReportPayloadBody::new(
        sections,
        vec!["staffAmlTrainingCompletion"],
    ))
}

/// `AML-A`: the annual AML return; the figures of the year plus the MLRO's narrative.
pub async fn build_annual_aml_return(
    conn: &mut PgConnection,
    range: PeriodRange,
) -> Result<ReportPayloadBody, WorkerError> {
    let quarterly = build_quarterly_aml_return(conn, range).await?;
    let tiers = sqlx::query(
        "SELECT risk_tier::text AS risk_tier, count(*)::int AS n FROM merchants GROUP BY risk_tier",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let mut sections = quarterly.sections.as_object().cloned().unwrap_or_default();
    sections.insert(
        "merchantRiskTiersAtGeneration".to_owned(),
        Value::Object(as_counts(&tiers, "risk_tier")?),
    );
    Ok(ReportPayloadBody::new(
        Value::Object(sections),
        vec![
            "staffAmlTrainingCompletion",
            "riskAssessmentNarrative",
            "policyAndControlChanges",
            "auditFindings",
        ],
    ))
}

/// `LTR`: one line per successful attempt at or above the threshold in the batch.
pub async fn build_large_transaction_batch(
    conn: &mut PgConnection,
    range: PeriodRange,
    threshold: &str,
    currency: &str,
    limit: usize,
) -> Result<ReportPayloadBody, WorkerError> {
    let threshold_value = decimal(Some(threshold));
    let limit = i64::try_from(limit.max(1)).unwrap_or(i64::MAX);
    let rows = sqlx::query(
        "SELECT a.reference, a.created_at AS date, a.requested_amount::text AS amount, a.currency,
                r.code AS rail, a.merchant_id::text AS merchant_id, a.status::text AS status
           FROM payment_attempts a JOIN rails r ON r.id = a.rail_id
          WHERE a.created_at >= $1 AND a.created_at < $2 AND a.env = 'LIVE'
            AND a.currency = $3 AND a.requested_amount >= $4::numeric
            AND a.status IN ('SUCCEEDED', 'PARTIALLY_REFUNDED', 'REFUNDED', 'DISPUTED')
          ORDER BY a.created_at ASC, a.id ASC LIMIT $5",
    )
    .bind(range.start.naive_utc())
    .bind(range.end.naive_utc())
    .bind(currency)
    .bind(threshold_value)
    .bind(limit.saturating_add(1))
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
    let truncated = i64::try_from(rows.len()).unwrap_or(i64::MAX) > limit;
    let kept = if truncated {
        &rows[..usize::try_from(limit).unwrap_or(rows.len())]
    } else {
        &rows[..]
    };
    let transactions: Vec<Value> = kept
        .iter()
        .map(|row| {
            let date: NaiveDateTime = row
                .try_get("date")
                .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?;
            Ok::<_, WorkerError>(json!({
                "reference": row.try_get::<String, _>("reference")
                    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?,
                "date": date.and_utc().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                "amount": numeric_text(&row.try_get::<String, _>("amount")
                    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?),
                "currency": row.try_get::<String, _>("currency")
                    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?,
                "rail": row.try_get::<String, _>("rail")
                    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?,
                "merchantId": row.try_get::<String, _>("merchant_id")
                    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?,
                "status": row.try_get::<String, _>("status")
                    .map_err(|error| WorkerError::Failed(format!("regulatory payload: {error}")))?,
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let sections = json!({
        "threshold": threshold,
        "currency": currency,
        "transactions": transactions,
        "transactionCount": kept.len(),
        "truncated": truncated,
    });
    Ok(ReportPayloadBody::new(
        sections,
        if truncated {
            vec!["batchTruncatedAtLimit"]
        } else {
            Vec::new()
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_four_decimal_strings() {
        assert_eq!(rate(1, 3), "0.3333");
        assert_eq!(rate(0, 0), "0.0000");
        assert_eq!(rate(2, 2), "1.0000");
    }

    #[test]
    fn amounts_are_normalised_to_four_decimals() {
        assert_eq!(numeric_text("10"), "10.0000");
        assert_eq!(numeric_text("10.5"), "10.5000");
        assert_eq!(numeric_text("0"), "0.0000");
    }

    #[test]
    fn pending_sections_carry_the_typescript_labels() {
        let body = ReportPayloadBody::new(json!({}), vec!["a", "b"]);
        assert_eq!(body.pending, vec!["a", "b"]);
    }
}
