//! `core-rs cases backfill` — type-aware operator-case backfill (`backfillOperatorCases.ts`).

#![forbid(unsafe_code)]

use clap::Subcommand;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use pg_workers::cases::{case_metadata, CaseKind};

/// `core-rs cases …`.
#[derive(Debug, Subcommand)]
pub enum CasesCommand {
    /// Backfill the type-aware fields and seed the append-only timeline.
    Backfill,
}

/// Run the backfill (idempotent).
pub async fn run(pool: &PgPool, command: CasesCommand) -> Result<(), String> {
    match command {
        CasesCommand::Backfill => backfill(pool).await,
    }
}

/// `backfillOperatorCases.ts` overrides a missing backup case title with a human sentence.
/// `case_metadata` produces `backup_failed: target`; the TypeScript backfill writes
/// `Backup failed: target` / `Backup issue: target`.
fn backup_title(code: &str, target: &str) -> Option<String> {
    if !code.starts_with("BACKUP_") {
        return None;
    }
    let label = if code == "BACKUP_FAILED" {
        "Backup failed"
    } else {
        "Backup issue"
    };
    Some(format!("{label}: {target}"))
}

async fn backfill(pool: &PgPool) -> Result<(), String> {
    let rows = sqlx::query(
        "SELECT id, created_at, updated_at, case_number, attempt_id, reconciliation_item_id,
                kind::text AS kind, case_type, source, domain, confidentiality, title_key,
                title_text, summary, details_json, subject_type, subject_id, subject_label,
                state::text AS state, resolved_at, resolution_notes, subject_key
           FROM operator_cases
          ORDER BY created_at ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| error.to_string())?;

    let mut updated = 0_u64;
    for row in rows {
        let id: Uuid = row.try_get("id").map_err(|error| error.to_string())?;
        let created_at: chrono::NaiveDateTime = row
            .try_get("created_at")
            .map_err(|error| error.to_string())?;
        let updated_at: chrono::NaiveDateTime = row
            .try_get("updated_at")
            .map_err(|error| error.to_string())?;
        let case_number: i32 = row
            .try_get("case_number")
            .map_err(|error| error.to_string())?;
        let kind_text: String = row.try_get("kind").map_err(|error| error.to_string())?;
        let state: String = row.try_get("state").map_err(|error| error.to_string())?;
        let subject_key: Option<String> = row
            .try_get("subject_key")
            .map_err(|error| error.to_string())?;
        let attempt_id: Option<Uuid> = row
            .try_get("attempt_id")
            .map_err(|error| error.to_string())?;
        let reconciliation_item_id: Option<Uuid> = row
            .try_get("reconciliation_item_id")
            .map_err(|error| error.to_string())?;
        let mut summary: Option<String> =
            row.try_get("summary").map_err(|error| error.to_string())?;
        let title_text: Option<String> = row
            .try_get("title_text")
            .map_err(|error| error.to_string())?;
        let case_type: Option<String> = row
            .try_get("case_type")
            .map_err(|error| error.to_string())?;
        let _source: Option<String> = row.try_get("source").map_err(|error| error.to_string())?;
        let _domain: Option<String> = row.try_get("domain").map_err(|error| error.to_string())?;
        let _confidentiality: String = row
            .try_get("confidentiality")
            .map_err(|error| error.to_string())?;
        let _title_key: Option<String> = row
            .try_get("title_key")
            .map_err(|error| error.to_string())?;
        let _details_json: Option<serde_json::Value> = row
            .try_get("details_json")
            .map_err(|error| error.to_string())?;
        let subject_type: Option<String> = row
            .try_get("subject_type")
            .map_err(|error| error.to_string())?;
        let subject_id: Option<String> = row
            .try_get("subject_id")
            .map_err(|error| error.to_string())?;
        let _subject_label: Option<String> = row
            .try_get("subject_label")
            .map_err(|error| error.to_string())?;
        let _resolved_at: Option<chrono::NaiveDateTime> = row
            .try_get("resolved_at")
            .map_err(|error| error.to_string())?;
        let resolution_notes: Option<String> = row
            .try_get("resolution_notes")
            .map_err(|error| error.to_string())?;

        // A missing summary on a resolved or legacy row is rebuilt from the origin audit row.
        if summary.is_none() || state == "RESOLVED" {
            let origin: Option<serde_json::Value> = sqlx::query_scalar(
                "SELECT after_json FROM audit_log
                  WHERE entity_type = 'OPERATOR_CASE' AND entity_id = $1
                    AND action IN ('PLATFORM_MONITOR_CASE_RAISED', 'REGULATORY_REPORT_OVERDUE')
                  ORDER BY created_at ASC LIMIT 1",
            )
            .bind(id.to_string())
            .fetch_optional(pool)
            .await
            .map_err(|error| error.to_string())?;
            if let Some(detail) = origin
                .as_ref()
                .and_then(|value| value.get("detail"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                summary = Some(detail.to_owned());
            }
        }

        let mut report_title: Option<String> = None;
        let report_id = if subject_type.as_deref() == Some("REGULATORY_REPORT") {
            subject_id.clone()
        } else {
            subject_key
                .as_deref()
                .and_then(|key| key.strip_prefix("report.overdue:"))
                .map(str::to_owned)
        };
        if let Some(report_id) = report_id {
            if let Ok(report) = sqlx::query(
                "SELECT report_code, period_key, status::text AS status, due_at
                   FROM regulatory_reports WHERE id = $1",
            )
            .bind(Uuid::parse_str(&report_id).map_err(|error| error.to_string())?)
            .fetch_one(pool)
            .await
            {
                let code: String = report.try_get("report_code").unwrap_or_default();
                let period: String = report.try_get("period_key").unwrap_or_default();
                let state: String = report.try_get("status").unwrap_or_default();
                let due_at: Option<chrono::NaiveDateTime> = report.try_get("due_at").ok();
                let label = [code, period]
                    .into_iter()
                    .filter(|value| !value.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                summary = Some(format!(
                    "Regulatory report {label} was due {} and is still {state}.",
                    due_at
                        .map(|value| value.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
                        .unwrap_or_else(|| "unknown".to_owned())
                ));
                report_title = Some(format!("Regulatory report {label} overdue"));
            }
        }

        let kind = match kind_text.as_str() {
            "UNKNOWN" => Some(CaseKind::Unknown),
            "HELD" => Some(CaseKind::Held),
            "CONFLICT" => Some(CaseKind::Conflict),
            "MISMATCH" => Some(CaseKind::Mismatch),
            "LATE_SUCCESS" => Some(CaseKind::LateSuccess),
            "MANUAL_REVIEW" => Some(CaseKind::ManualReview),
            "UNMATCHED_STATEMENT" => Some(CaseKind::UnmatchedStatement),
            _ => None,
        };
        let notes = summary
            .clone()
            .unwrap_or_else(|| resolution_notes.clone().unwrap_or_default());
        let meta = case_metadata(
            subject_key.as_deref(),
            kind,
            attempt_id.is_some(),
            reconciliation_item_id.is_some(),
            &notes,
            title_text.as_deref(),
        );
        let target = subject_key
            .as_deref()
            .unwrap_or_default()
            .split(':')
            .rfind(|segment| !segment.is_empty())
            .unwrap_or("backup")
            .to_owned();
        let next_title = if report_title.is_some() && case_type.as_deref() == Some("REPORT_OVERDUE")
        {
            report_title
                .clone()
                .unwrap_or_else(|| meta.title_text.clone())
        } else {
            title_text
                .clone()
                .or_else(|| backup_title(meta.case_type.code, &target))
                .unwrap_or_else(|| meta.title_text.clone())
        };
        let reference = format!("CASE-{}-{case_number:05}", created_at.format("%Y"));

        sqlx::query(
            "UPDATE operator_cases
                SET case_type = COALESCE(case_type, $2),
                    source = COALESCE(source, $3),
                    domain = COALESCE(domain, $4),
                    confidentiality = CASE WHEN confidentiality = 'NORMAL' AND $5 <> 'NORMAL' THEN $5 ELSE confidentiality END,
                    title_key = COALESCE(title_key, $6),
                    title_text = CASE WHEN $7 <> '' THEN $7 ELSE title_text END,
                    summary = CASE WHEN state = 'RESOLVED' OR summary IS NULL THEN COALESCE($8, summary) ELSE summary END,
                    details_json = COALESCE(details_json, $9::jsonb),
                    subject_type = COALESCE(subject_type, $10),
                    subject_id = COALESCE(subject_id, $11),
                    subject_label = COALESCE(subject_label, $12),
                    resolved_at = CASE WHEN state = 'RESOLVED' AND resolved_at IS NULL THEN $13 ELSE resolved_at END,
                    updated_at = now()
              WHERE id = $1",
        )
        .bind(id)
        .bind(meta.case_type.code)
        .bind(meta.case_type.source)
        .bind(meta.case_type.domain)
        .bind(meta.case_type.confidentiality)
        .bind(&meta.title_key)
        .bind(&next_title)
        .bind(&meta.summary)
        .bind(meta.details_json.clone())
        .bind(meta.case_type.subject_type)
        .bind(&meta.subject_id)
        .bind(&meta.subject_label)
        .bind(updated_at)
        .execute(pool)
        .await
        .map_err(|error| error.to_string())?;

        let event_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM operator_case_events WHERE case_id = $1")
                .bind(id)
                .fetch_one(pool)
                .await
                .map_err(|error| error.to_string())?;
        if event_count == 0 {
            let event_summary = if next_title.is_empty() {
                reference
            } else {
                next_title.clone()
            };
            sqlx::query(
                "INSERT INTO operator_case_events (id, case_id, created_at, event_type, actor_type,
                                                   summary, details_json)
                 VALUES ($1, $2, $3, 'OPENED', 'SYSTEM', $4, $5::jsonb)",
            )
            .bind(pg_types::new_v7())
            .bind(id)
            .bind(created_at)
            .bind(event_summary)
            .bind(meta.details_json.clone())
            .execute(pool)
            .await
            .map_err(|error| error.to_string())?;
        } else if (state == "RESOLVED" || summary.is_none()) && !meta.summary.is_empty() {
            sqlx::query(
                "UPDATE operator_case_events SET summary = $2, details_json = $3::jsonb
                  WHERE case_id = $1 AND event_type = 'OPENED'",
            )
            .bind(id)
            .bind(&next_title)
            .bind(meta.details_json.clone())
            .execute(pool)
            .await
            .map_err(|error| error.to_string())?;
        }

        let link_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM operator_case_links WHERE case_id = $1")
                .bind(id)
                .fetch_one(pool)
                .await
                .map_err(|error| error.to_string())?;
        if link_count == 0 {
            if let (subject_type, Some(subject_id)) =
                (meta.case_type.subject_type, meta.subject_id.clone())
            {
                if !subject_type.is_empty() {
                    let _ = sqlx::query(
                        "INSERT INTO operator_case_links (id, case_id, created_at, link_type, target_id,
                                                          label_key, label_text)
                         VALUES ($1, $2, now(), $3, $4, $5, $6)",
                    )
                    .bind(pg_types::new_v7())
                    .bind(id)
                    .bind(subject_type)
                    .bind(subject_id)
                    .bind(&meta.title_key)
                    .bind(&meta.subject_label)
                    .execute(pool)
                    .await;
                }
            }
        }
        let _ = target;
        updated += 1;
    }
    println!("Backfilled {updated} operator case(s).");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_reference_shape() {
        let reference = format!("CASE-{}-{:05}", 2026, 42);
        assert_eq!(reference, "CASE-2026-00042");
    }

    #[test]
    fn backup_titles_match_the_typescript_backfill() {
        assert_eq!(
            backup_title("BACKUP_FAILED", "backup:nightly").as_deref(),
            Some("Backup failed: backup:nightly")
        );
        assert_eq!(
            backup_title("BACKUP_INCONSISTENT", "backup:nightly").as_deref(),
            Some("Backup issue: backup:nightly")
        );
        assert_eq!(backup_title("ROUTE_HEALTH", "route:1"), None);
    }
}
