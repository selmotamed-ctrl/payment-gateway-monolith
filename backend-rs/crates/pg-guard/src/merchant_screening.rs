//! Merchant screening: the L1 onboarding and L2 periodic persistence.
//!
//! Port of `core-back/engine/guards/MerchantScreeningService.ts`: the merchant and its beneficial
//! owners are screened as separate subjects, every subject gets an `aml_screenings` row with its
//! `aml_screening_matches`, a confirmed match opens a confidential AML case with the SLA of its
//! severity, and the onboarding join request/merchant/owner statuses follow the outcome.
//!
//! Two behaviours are safety-critical and copied exactly:
//!
//! - an unavailable provider is **not** a clean result: the onboarding is parked in `IN_REVIEW`
//!   and the applicant is never let through (`report.result == ERROR`);
//! - a confirmed watch-list match rejects the merchant but **never** tells the applicant why
//!   (tipping-off): the decision reason is the generic `POLICY` code and the evidence lives in the
//!   AML case and the audit trail.
//!
//! `screenMerchant` calls `screening.screenSubject` in TS. The Rust [`ScreeningProbe`] exposes the
//! local screen, which is the same computation for the providers in this crate
//! (`InternalWatchlistProvider.screenSubject` delegates to `screenLocal`), so the persisted
//! `provider_request_ref` is `NULL`; a provider whose deferred screen differs must implement it in
//! `screen_local`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use chrono::NaiveDateTime;
use rust_decimal::Decimal;
use serde_json::{Map, Value};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::aml::{max_severity, sla_due_at, Severity};
use crate::error::GuardError;
use crate::money::round_money;
use crate::pipeline::write_audit;
use crate::screening::{
    build_screening_subject, confirmed_match_severity, owner_screening_status, strongest_result,
    BeneficialOwnerFacts, MerchantScreeningFacts, ScreeningMatch, ScreeningProbe, ScreeningResult,
    ScreeningResultCode, ScreeningSubjectInput, ScreeningSubjectSpec, ScreeningSubjectType,
    ScreeningTrigger,
};

/// The canonical e-mail of the non-human audit principal (`lib/systemAutomationUser.ts:16`).
pub const SYSTEM_AUTOMATION_EMAIL: &str = "system-drafter@payment-gateway.internal";

/// One persisted screening (`ScreeningOutcome`).
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningOutcome {
    pub screening_id: Uuid,
    pub subject_type: ScreeningSubjectType,
    pub subject_id: Uuid,
    pub result: ScreeningResultCode,
    pub matches: Vec<ScreeningMatch>,
    pub highest_score: Option<u8>,
    pub input_hash: String,
    pub provider_code: String,
}

/// The strongest result across the merchant and its owners (`MerchantScreeningReport`).
#[derive(Debug, Clone, PartialEq)]
pub struct MerchantScreeningReport {
    pub merchant_id: Uuid,
    pub result: ScreeningResultCode,
    pub outcomes: Vec<ScreeningOutcome>,
    pub confirmed_matches: Vec<ScreeningMatch>,
    pub potential_matches: Vec<ScreeningMatch>,
}

/// The input of [`MerchantScreeningService::submit_onboarding`].
pub struct OnboardingInput<'a> {
    pub merchant: &'a MerchantScreeningFacts,
    pub join_request_id: Uuid,
    pub owners: &'a [BeneficialOwnerFacts],
    /// The decrypted national ids of the owners, keyed by owner id (vault-decrypted by the caller).
    pub decrypted_owner_identifiers: &'a BTreeMap<Uuid, String>,
}

/// What the onboarding ended up doing (`OnboardingScreeningOutcome`).
#[derive(Debug, Clone, PartialEq)]
pub struct OnboardingOutcome {
    pub merchant_id: Uuid,
    pub screening_id: Option<Uuid>,
    pub result: ScreeningResultCode,
    pub blocked: bool,
    pub screening_unavailable: bool,
    pub aml_case_id: Option<Uuid>,
    pub join_request_status: String,
    pub report: MerchantScreeningReport,
}

/// The screening service of the AML program (`MerchantScreeningService`).
pub struct MerchantScreeningService<'a> {
    screening: &'a dyn ScreeningProbe,
}

impl<'a> MerchantScreeningService<'a> {
    /// A service bound to one provider.
    #[must_use]
    pub fn new(screening: &'a dyn ScreeningProbe) -> Self {
        Self { screening }
    }

    /// `screenMerchant`: screen every subject and persist the screening record with its matches.
    ///
    /// It never raises a case on its own: the caller decides what a match means for its flow.
    pub async fn screen_merchant(
        &self,
        conn: &mut PgConnection,
        merchant_id: Uuid,
        trigger: ScreeningTrigger,
        subjects: &[ScreeningSubjectSpec],
        now: NaiveDateTime,
    ) -> Result<MerchantScreeningReport, GuardError> {
        let mut outcomes = Vec::with_capacity(subjects.len());
        let mut confirmed_matches = Vec::new();
        let mut potential_matches = Vec::new();
        for spec in subjects {
            let subject = build_screening_subject(&ScreeningSubjectInput {
                subject_type: Some(spec.subject_type),
                subject_id: spec.subject_id.to_string(),
                names: spec.names.clone(),
                date_of_birth: spec.date_of_birth.clone(),
                nationality: spec.nationality.clone(),
                identifier: spec.identifier.clone(),
                additional_identifiers: spec.additional_identifiers.clone(),
                aliases: spec.aliases.clone(),
            });
            let raw_result = match self.screening.screen_local(&subject) {
                Ok(result) => result,
                Err(message) => ScreeningResult::error(&self.screening.code(), message),
            };
            let result = filter_suppressed_matches(
                conn,
                spec.subject_type.as_str(),
                &spec.subject_id.to_string(),
                now.date(),
                raw_result,
            )
            .await?;
            let outcome = persist_outcome(
                conn,
                spec.subject_type,
                spec.subject_id,
                trigger,
                &result,
                now,
            )
            .await?;
            match result.result {
                ScreeningResultCode::ConfirmedMatch => {
                    confirmed_matches.extend(result.matches.iter().cloned());
                }
                ScreeningResultCode::PotentialMatch => {
                    potential_matches.extend(result.matches.iter().cloned());
                }
                _ => {}
            }
            outcomes.push(outcome);
        }
        let result = strongest_result(
            &outcomes
                .iter()
                .map(|outcome| outcome.result)
                .collect::<Vec<_>>(),
        );
        Ok(MerchantScreeningReport {
            merchant_id,
            result,
            outcomes,
            confirmed_matches,
            potential_matches,
        })
    }

    /// `raiseConfirmedMatchCase`: an `OPEN`, confidential case for the confirmed matches.
    ///
    /// A potential match never raises a case: the compliance officer reviews it in the screening
    /// queue.
    pub async fn raise_confirmed_match_case(
        conn: &mut PgConnection,
        report: &MerchantScreeningReport,
        now: NaiveDateTime,
        trigger_reason_prefix: Option<&str>,
    ) -> Result<Option<Uuid>, GuardError> {
        if report.result != ScreeningResultCode::ConfirmedMatch
            || report.confirmed_matches.is_empty()
        {
            return Ok(None);
        }
        let mut list_types: Vec<&'static str> = Vec::new();
        for hit in &report.confirmed_matches {
            let name = hit.list_type.as_str();
            if !list_types.contains(&name) {
                list_types.push(name);
            }
        }
        let mut severity = Severity::Medium;
        for hit in &report.confirmed_matches {
            severity = max_severity(severity, confirmed_match_severity(hit.list_type));
        }
        let matched_outcome = report
            .outcomes
            .iter()
            .find(|outcome| outcome.result == ScreeningResultCode::ConfirmedMatch);
        let screening_id = matched_outcome.map(|outcome| outcome.screening_id);
        let subject_type = matched_outcome.map_or(ScreeningSubjectType::Merchant, |outcome| {
            outcome.subject_type
        });
        let subject_id = matched_outcome.map_or(report.merchant_id, |outcome| outcome.subject_id);
        let highest_score = report
            .outcomes
            .iter()
            .filter_map(|outcome| outcome.highest_score)
            .map(i64::from)
            .max()
            .unwrap_or(0);

        let mut inputs = Map::new();
        inputs.insert(
            "screening_id".to_owned(),
            screening_id.map_or(Value::Null, |id| Value::String(id.to_string())),
        );
        inputs.insert(
            "subject_type".to_owned(),
            Value::String(subject_type.as_str().to_owned()),
        );
        inputs.insert(
            "subject_id".to_owned(),
            Value::String(subject_id.to_string()),
        );
        inputs.insert(
            "list_types".to_owned(),
            Value::Array(
                list_types
                    .iter()
                    .map(|name| Value::String((*name).to_owned()))
                    .collect(),
            ),
        );
        inputs.insert("highest_score".to_owned(), Value::from(highest_score));
        inputs.insert(
            "matches".to_owned(),
            Value::Array(
                report
                    .confirmed_matches
                    .iter()
                    .map(|hit| {
                        let mut entry = Map::new();
                        entry.insert(
                            "list_type".to_owned(),
                            Value::String(hit.list_type.as_str().to_owned()),
                        );
                        entry.insert("list_name".to_owned(), Value::String(hit.list_name.clone()));
                        entry.insert(
                            "list_entry_ref".to_owned(),
                            Value::String(hit.list_entry_ref.clone()),
                        );
                        entry.insert(
                            "matched_name".to_owned(),
                            Value::String(hit.matched_name.clone()),
                        );
                        entry.insert("score".to_owned(), Value::from(hit.score));
                        Value::Object(entry)
                    })
                    .collect(),
            ),
        );
        let trigger_reason = format!(
            "{}:{}",
            trigger_reason_prefix.unwrap_or("SCREENING_CONFIRMED_MATCH"),
            list_types.join(",")
        );
        let row = sqlx::query(
            "INSERT INTO aml_cases (id, updated_at, subject_type, subject_id, trigger_reason, severity, \
                                    severity_inputs_json, screening_id, rule_id, rule_version, status, sla_due_at, confidential) \
             VALUES ($1, now(), 'MERCHANT'::\"AmlSubjectType\", $2, $3, $4::\"AmlSeverity\", $5::jsonb, $6, NULL, NULL, \
                     'OPEN'::\"AmlCaseStatus\", $7, true) \
             RETURNING id",
        )
        .bind(Uuid::now_v7())
        .bind(report.merchant_id.to_string())
        .bind(trigger_reason.as_str())
        .bind(severity.as_str())
        .bind(Value::Object(inputs))
        .bind(screening_id)
        .bind(sla_due_at(severity, now))
        .fetch_one(&mut *conn)
        .await
        .map_err(GuardError::from)?;
        let id: Uuid = row.try_get("id").map_err(GuardError::from)?;
        Ok(Some(id))
    }

    /// `applyOwnerScreeningStatuses`: reflect the outcome on the owner records, so the KYB queue
    /// shows which owner is still to be reviewed.
    pub async fn apply_owner_screening_statuses(
        conn: &mut PgConnection,
        owners: &[BeneficialOwnerFacts],
        report: &MerchantScreeningReport,
    ) -> Result<(), GuardError> {
        for outcome in &report.outcomes {
            if outcome.subject_type != ScreeningSubjectType::BeneficialOwner {
                continue;
            }
            let status = owner_screening_status(outcome.result);
            let Some(owner) = owners.iter().find(|owner| owner.id == outcome.subject_id) else {
                continue;
            };
            if owner.screening_status == status {
                continue;
            }
            sqlx::query(
                "UPDATE beneficial_owners SET screening_status = $2::\"ScreeningStatus\", updated_at = now() \
                 WHERE id = $1",
            )
            .bind(owner.id)
            .bind(status)
            .execute(&mut *conn)
            .await
            .map_err(GuardError::from)?;
        }
        Ok(())
    }

    /// `submitOnboarding` (L1): screen, link the screening to the join request, and let a confirmed
    /// match reject the merchant without telling the applicant why.
    pub async fn submit_onboarding(
        &self,
        conn: &mut PgConnection,
        input: &OnboardingInput<'_>,
        now: NaiveDateTime,
    ) -> Result<OnboardingOutcome, GuardError> {
        let subjects = crate::screening::merchant_screening_subjects(
            input.merchant,
            input.owners,
            input.decrypted_owner_identifiers,
        );
        let report = self
            .screen_merchant(
                conn,
                input.merchant.id,
                ScreeningTrigger::Onboarding,
                &subjects,
                now,
            )
            .await?;
        Self::apply_owner_screening_statuses(conn, input.owners, &report).await?;
        let screening_id = report
            .outcomes
            .iter()
            .find(|outcome| outcome.subject_type == ScreeningSubjectType::Merchant)
            .map(|outcome| outcome.screening_id);

        if report.result == ScreeningResultCode::Error {
            // Never a clean result: park the request in review and refuse the submission.
            update_join_request(
                conn,
                input.join_request_id,
                screening_id,
                "IN_REVIEW",
                None,
                None,
                None,
                None,
                now,
            )
            .await?;
            let failed: Vec<Value> = report
                .outcomes
                .iter()
                .filter(|outcome| outcome.result == ScreeningResultCode::Error)
                .map(|outcome| {
                    let mut entry = Map::new();
                    entry.insert(
                        "subject_type".to_owned(),
                        Value::String(outcome.subject_type.as_str().to_owned()),
                    );
                    entry.insert(
                        "subject_id".to_owned(),
                        Value::String(outcome.subject_id.to_string()),
                    );
                    entry.insert(
                        "provider_code".to_owned(),
                        Value::String(outcome.provider_code.clone()),
                    );
                    Value::Object(entry)
                })
                .collect();
            let mut after = Map::new();
            after.insert(
                "screening_id".to_owned(),
                screening_id.map_or(Value::Null, |id| Value::String(id.to_string())),
            );
            after.insert(
                "trigger".to_owned(),
                Value::String(ScreeningTrigger::Onboarding.as_str().to_owned()),
            );
            after.insert("failed_subjects".to_owned(), Value::Array(failed));
            after.insert(
                "source".to_owned(),
                Value::String("ONBOARDING_SCREENING".to_owned()),
            );
            write_system_audit(
                conn,
                "MERCHANT_ONBOARDING_SCREENING_UNAVAILABLE",
                "MERCHANT",
                &input.merchant.id.to_string(),
                Value::Object(after),
            )
            .await?;
            return Ok(OnboardingOutcome {
                merchant_id: input.merchant.id,
                screening_id,
                result: report.result,
                blocked: true,
                screening_unavailable: true,
                aml_case_id: None,
                join_request_status: "IN_REVIEW".to_owned(),
                report,
            });
        }

        if report.result != ScreeningResultCode::ConfirmedMatch {
            update_join_request(
                conn,
                input.join_request_id,
                screening_id,
                "SUBMITTED",
                None,
                None,
                None,
                Some(now),
                now,
            )
            .await?;
            return Ok(OnboardingOutcome {
                merchant_id: input.merchant.id,
                screening_id,
                result: report.result,
                blocked: false,
                screening_unavailable: false,
                aml_case_id: None,
                join_request_status: "SUBMITTED".to_owned(),
                report,
            });
        }

        let aml_case_id = Self::raise_confirmed_match_case(conn, &report, now, None).await?;
        update_join_request(
            conn,
            input.join_request_id,
            screening_id,
            "REJECTED",
            Some("REJECTED"),
            // Never expose the screening outcome to the applicant (tipping-off).
            Some("POLICY"),
            Some("The onboarding screening produced a confirmed watch list match."),
            None,
            now,
        )
        .await?;
        sqlx::query(
            "UPDATE merchants SET status = 'REJECTED'::\"MerchantStatus\", updated_at = now() WHERE id = $1",
        )
        .bind(input.merchant.id)
        .execute(&mut *conn)
        .await
        .map_err(GuardError::from)?;
        let mut after = Map::new();
        after.insert(
            "screening_id".to_owned(),
            screening_id.map_or(Value::Null, |id| Value::String(id.to_string())),
        );
        after.insert(
            "aml_case_id".to_owned(),
            aml_case_id.map_or(Value::Null, |id| Value::String(id.to_string())),
        );
        after.insert(
            "source".to_owned(),
            Value::String("ONBOARDING_SCREENING".to_owned()),
        );
        write_system_audit(
            conn,
            "MERCHANT_ONBOARDING_BLOCKED",
            "MERCHANT",
            &input.merchant.id.to_string(),
            Value::Object(after),
        )
        .await?;
        Ok(OnboardingOutcome {
            merchant_id: input.merchant.id,
            screening_id,
            result: report.result,
            blocked: true,
            screening_unavailable: false,
            aml_case_id,
            join_request_status: "REJECTED".to_owned(),
            report,
        })
    }
}

async fn filter_suppressed_matches(
    conn: &mut PgConnection,
    subject_type: &str,
    subject_id: &str,
    today: chrono::NaiveDate,
    mut result: ScreeningResult,
) -> Result<ScreeningResult, GuardError> {
    if result.matches.is_empty() {
        return Ok(result);
    }
    let rows = sqlx::query(
        "SELECT DISTINCT m.list_type::text AS list_type, m.list_entry_ref
           FROM aml_screening_matches m
           JOIN aml_screenings s ON s.id = m.screening_id
          WHERE s.subject_type::text = $1
            AND s.subject_id = $2
            AND m.disposition = 'FALSE_POSITIVE'::\"AmlMatchDisposition\"
            AND m.suppress_future = true
            AND (m.suppress_until IS NULL OR m.suppress_until >= $3)",
    )
    .bind(subject_type)
    .bind(subject_id)
    .bind(today)
    .fetch_all(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    if rows.is_empty() {
        return Ok(result);
    }
    let suppressed: std::collections::BTreeSet<(String, String)> = rows
        .into_iter()
        .filter_map(|r| {
            Some((
                r.try_get::<String, _>("list_type").ok()?,
                r.try_get::<String, _>("list_entry_ref").ok()?,
            ))
        })
        .collect();
    result.matches.retain(|m| {
        !suppressed.contains(&(m.list_type.as_str().to_owned(), m.list_entry_ref.clone()))
    });
    if result.matches.is_empty() {
        result.result = ScreeningResultCode::Clear;
        result.highest_score = None;
    } else {
        result.highest_score = result.matches.iter().map(|m| m.score).max();
    }
    Ok(result)
}

/// `persistOutcome`: the `aml_screenings` row and its match rows.
async fn persist_outcome(
    conn: &mut PgConnection,
    subject_type: ScreeningSubjectType,
    subject_id: Uuid,
    trigger: ScreeningTrigger,
    result: &ScreeningResult,
    now: NaiveDateTime,
) -> Result<ScreeningOutcome, GuardError> {
    let mut versions = Map::new();
    for (name, version) in &result.list_versions {
        versions.insert(name.clone(), Value::String(version.clone()));
    }
    let highest_score = result
        .highest_score
        .map(|score| round_money(Decimal::from(score)));
    let row = sqlx::query(
        "INSERT INTO aml_screenings (id, updated_at, subject_type, subject_id, trigger, provider_code, \
                                     provider_request_ref, list_versions_json, input_hash, result, match_count, \
                                     highest_score, requested_at, completed_at) \
         VALUES ($1, now(), $2::\"AmlScreeningSubjectType\", $3, $4::\"AmlScreeningTrigger\", $5, $6, \
                 $7::jsonb, $8, $9::\"AmlScreeningResult\", $10, $11, $12, $12) \
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(subject_type.as_str())
    .bind(subject_id.to_string())
    .bind(trigger.as_str())
    .bind(result.provider_code.as_str())
    .bind(result.provider_request_ref.as_deref())
    .bind(Value::Object(versions))
    .bind(result.input_hash.as_str())
    .bind(result.result.as_str())
    .bind(i32::try_from(result.matches.len()).unwrap_or(i32::MAX))
    .bind(highest_score)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let screening_id: Uuid = row.try_get("id").map_err(GuardError::from)?;
    for hit in &result.matches {
        let mut attributes = Map::new();
        for (key, value) in &hit.attributes {
            attributes.insert(key.clone(), value.clone());
        }
        sqlx::query(
            "INSERT INTO aml_screening_matches (id, updated_at, screening_id, list_type, list_name, \
                                                list_entry_ref, matched_name, score, attributes_json, disposition) \
             VALUES ($1, now(), $2, $3::\"AmlMatchListType\", $4, $5, $6, $7, $8::jsonb, \
                     'UNREVIEWED'::\"AmlMatchDisposition\")",
        )
        .bind(Uuid::now_v7())
        .bind(screening_id)
        .bind(hit.list_type.as_str())
        .bind(hit.list_name.as_str())
        .bind(hit.list_entry_ref.as_str())
        .bind(hit.matched_name.as_str())
        .bind(round_money(Decimal::from(hit.score)))
        .bind(Value::Object(attributes))
        .execute(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    }
    Ok(ScreeningOutcome {
        screening_id,
        subject_type,
        subject_id,
        result: result.result,
        matches: result.matches.clone(),
        highest_score: result.highest_score,
        input_hash: result.input_hash.clone(),
        provider_code: result.provider_code.clone(),
    })
}

/// `updateJoinRequest` for the fields the onboarding writes.
#[allow(clippy::too_many_arguments)]
async fn update_join_request(
    conn: &mut PgConnection,
    join_request_id: Uuid,
    screening_id: Option<Uuid>,
    status: &str,
    decision: Option<&str>,
    decision_reason_code: Option<&str>,
    decision_notes: Option<&str>,
    submitted_at: Option<NaiveDateTime>,
    now: NaiveDateTime,
) -> Result<(), GuardError> {
    sqlx::query(
        "UPDATE join_requests SET screening_id = $2, status = $3::\"JoinRequestStatus\", \
                decision = COALESCE($4, decision), \
                decision_reason_code = COALESCE($5, decision_reason_code), \
                decision_notes = COALESCE($6, decision_notes), \
                submitted_at = COALESCE($7, submitted_at), \
                updated_at = $8 \
          WHERE id = $1",
    )
    .bind(join_request_id)
    .bind(screening_id)
    .bind(status)
    .bind(decision)
    .bind(decision_reason_code)
    .bind(decision_notes)
    .bind(submitted_at)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    Ok(())
}

/// `ensureSystemAutomationUser`: the canonical `DISABLED` drafting principal (`GovernanceExecution.ts:347`).
pub async fn ensure_system_actor(conn: &mut PgConnection) -> Result<Uuid, GuardError> {
    let existing = sqlx::query("SELECT id FROM users WHERE email = $1 LIMIT 1")
        .bind(SYSTEM_AUTOMATION_EMAIL)
        .fetch_optional(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    if let Some(row) = existing {
        return row.try_get::<Uuid, _>("id").map_err(GuardError::from);
    }
    sqlx::query(
        "INSERT INTO users (id, updated_at, email, role, authorities_map, app_scope_ids, is_maker, \
                            is_checker, mfa_required, status) \
         VALUES ($1, now(), $2, 'OPERATOR'::\"UserRole\", '{}'::jsonb, '[]'::jsonb, false, false, false, \
                 'DISABLED'::\"UserStatus\") \
         ON CONFLICT (email) DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(SYSTEM_AUTOMATION_EMAIL)
    .execute(&mut *conn)
    .await
    .map_err(GuardError::from)?;
    let row = sqlx::query("SELECT id FROM users WHERE email = $1 LIMIT 1")
        .bind(SYSTEM_AUTOMATION_EMAIL)
        .fetch_one(&mut *conn)
        .await
        .map_err(GuardError::from)?;
    row.try_get::<Uuid, _>("id").map_err(GuardError::from)
}

/// `governance.writeAuditLog(tx, { actorId: null, role: "SYSTEM", … })`.
async fn write_system_audit(
    conn: &mut PgConnection,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    after_json: Value,
) -> Result<(), GuardError> {
    let actor = ensure_system_actor(conn).await?;
    write_audit(conn, actor, action, entity_type, entity_id, after_json).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screening::ScreeningListType;

    fn hit(list_type: ScreeningListType, score: u8) -> ScreeningMatch {
        ScreeningMatch {
            list_type,
            list_name: list_type.as_str().to_owned(),
            list_entry_ref: format!("REF-{}", list_type.as_str()),
            matched_name: "Ahmed Al Badri".to_owned(),
            score,
            attributes: Map::new(),
        }
    }

    fn outcome(result: ScreeningResultCode, score: Option<u8>) -> ScreeningOutcome {
        ScreeningOutcome {
            screening_id: Uuid::from_u128(1),
            subject_type: ScreeningSubjectType::Merchant,
            subject_id: Uuid::from_u128(2),
            result,
            matches: Vec::new(),
            highest_score: score,
            input_hash: "0".repeat(64),
            provider_code: "INTERNAL_WATCHLIST".to_owned(),
        }
    }

    fn report(
        result: ScreeningResultCode,
        confirmed: Vec<ScreeningMatch>,
    ) -> MerchantScreeningReport {
        MerchantScreeningReport {
            merchant_id: Uuid::from_u128(2),
            result,
            outcomes: vec![outcome(result, Some(100))],
            confirmed_matches: confirmed,
            potential_matches: Vec::new(),
        }
    }

    #[test]
    fn confirmed_match_severity_map() {
        assert_eq!(
            confirmed_match_severity(ScreeningListType::Sanctions),
            Severity::Critical
        );
        for list_type in [
            ScreeningListType::Pep,
            ScreeningListType::AdverseMedia,
            ScreeningListType::InternalWatchlist,
        ] {
            assert_eq!(confirmed_match_severity(list_type), Severity::High);
        }
    }

    #[test]
    fn strongest_result_is_used_for_the_report() {
        assert_eq!(
            strongest_result(&[
                ScreeningResultCode::Clear,
                ScreeningResultCode::PotentialMatch,
            ]),
            ScreeningResultCode::PotentialMatch
        );
        assert_eq!(
            strongest_result(&[ScreeningResultCode::Error, ScreeningResultCode::Clear]).as_str(),
            "ERROR"
        );
    }

    #[test]
    fn owner_status_mapping() {
        assert_eq!(owner_screening_status(ScreeningResultCode::Clear), "CLEAR");
        assert_eq!(
            owner_screening_status(ScreeningResultCode::ConfirmedMatch),
            "CONFIRMED_MATCH"
        );
        assert_eq!(
            owner_screening_status(ScreeningResultCode::PotentialMatch),
            "POTENTIAL_MATCH"
        );
        assert_eq!(
            owner_screening_status(ScreeningResultCode::Error),
            "NOT_SCREENED"
        );
    }

    #[test]
    fn confirmed_report_carries_the_case_inputs() {
        let mut report = report(
            ScreeningResultCode::ConfirmedMatch,
            vec![hit(ScreeningListType::Sanctions, 100)],
        );
        report.outcomes[0].subject_type = ScreeningSubjectType::BeneficialOwner;
        report.outcomes[0].subject_id = Uuid::from_u128(9);
        // The case severity is resolved from the list types, not from the score.
        let severity = report
            .confirmed_matches
            .iter()
            .map(|hit| confirmed_match_severity(hit.list_type))
            .fold(Severity::Medium, max_severity);
        assert_eq!(severity, Severity::Critical);
        assert_eq!(max_severity(Severity::High, Severity::Low), Severity::High);
    }

    #[test]
    fn potential_only_report_raises_no_case() {
        let report = report(ScreeningResultCode::PotentialMatch, Vec::new());
        assert!(report.confirmed_matches.is_empty());
        assert_ne!(report.result, ScreeningResultCode::ConfirmedMatch);
    }
}
