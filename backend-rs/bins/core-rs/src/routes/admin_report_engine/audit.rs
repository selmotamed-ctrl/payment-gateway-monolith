//! Report Studio `spec_sha256` audit (P8-T01).
//!
//! Every stored report, header/footer and merchant report carries the content hash written at save
//! time. The hash must be reproducible from the stored `spec_json` after a `jsonb` round trip
//! (`canonicalJson` sorts every object's keys, so PostgreSQL's key reordering cannot change it).
//! A mismatch means the row was written by an older engine (or a direct SQL edit) and cannot be
//! trusted as the artefact its verification report describes. (The historical TypeScript chrome
//! save hashed the raw request text rather than the stored document, so a chrome row written that
//! way can legitimately mismatch; re-saving it through Chrome Studio stores the canonical hash.
//! The Rust chrome save already writes the canonical hash.)
//!
//! This is a **read-only audit**: it recomputes every hash and reports the rows whose stored hash
//! differs. It never rewrites a hash, because replacing a hash would silently bless content that
//! was never verified. An operator reviews each mismatch and either re-saves the spec through the
//! Studio (creating a new version) or restores the row from a known-good backup.
//!
//! It is exposed by `core-rs audit spec-hashes` (an operator CLI, not an HTTP route: the TypeScript
//! inventory has no such route, and inventing one would break the mounted-route parity gate). Report
//! and merchant-report hashes use the SDK's canonical `specContentSha256`; chrome is reported as
//! **non-canonical** informationally because the legacy TS save hashed the raw request text (and the
//! seed hashed a pre-JSONB object order) — `--strict-chrome` makes those mismatches fail too.
//!
//! The summary for each table is:
//!
//! ```json
//! { "checked": 12, "matched": 11, "mismatched": [ ... ], "mismatchCount": 1,
//!   "limit": 500, "truncated": false }
//! ```
//!
//! A `mismatched` row is `{ "id", "code", "version", "merchantId"? , "storedSha256",
//! "computedSha256" }`; `checked`/`matched` count the whole filtered set, so `mismatched` may be
//! truncated by `limit` without hiding the totals.

#![forbid(unsafe_code)]

use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

/// Hard cap for `--limit` (the totals are still complete).
pub const MAX_AUDIT_LIMIT: usize = 5_000;

/// One stored hash row, decoded from any of the three tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditedHash {
    pub id: Uuid,
    pub code: String,
    pub version: i32,
    pub merchant_id: Option<Uuid>,
    pub stored: Option<String>,
    pub computed: String,
}

impl AuditedHash {
    /// True when the stored hash is the recomputed one (case-insensitive hex).
    #[must_use]
    pub fn matches(&self) -> bool {
        hash_matches(self.stored.as_deref(), &self.computed)
    }

    /// The wire row of a mismatch.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut row = Map::new();
        row.insert("id".to_owned(), Value::String(self.id.to_string()));
        row.insert("code".to_owned(), Value::String(self.code.clone()));
        row.insert("version".to_owned(), Value::from(self.version));
        if let Some(merchant_id) = self.merchant_id {
            row.insert(
                "merchantId".to_owned(),
                Value::String(merchant_id.to_string()),
            );
        }
        row.insert(
            "storedSha256".to_owned(),
            self.stored
                .as_ref()
                .map_or(Value::Null, |hash| Value::String(hash.clone())),
        );
        row.insert(
            "computedSha256".to_owned(),
            Value::String(self.computed.clone()),
        );
        Value::Object(row)
    }
}

/// Compare a stored hash with a recomputed one. Missing/empty hashes never match.
#[must_use]
pub fn hash_matches(stored: Option<&str>, computed: &str) -> bool {
    stored.is_some_and(|stored| {
        let stored = stored.trim();
        !stored.is_empty() && stored.eq_ignore_ascii_case(computed)
    })
}

/// The summary of one table.
#[must_use]
pub fn summarize(rows: &[AuditedHash], limit: usize) -> Value {
    let mismatched: Vec<&AuditedHash> = rows.iter().filter(|row| !row.matches()).collect();
    let total = mismatched.len();
    let shown: Vec<Value> = mismatched
        .iter()
        .take(limit)
        .map(|row| row.to_json())
        .collect();
    json!({
        "checked": rows.len(),
        "matched": rows.len() - total,
        "mismatched": shown,
        "mismatchCount": total,
        "limit": limit,
        "truncated": total > limit,
    })
}

fn decode_row(
    row: &sqlx::postgres::PgRow,
    with_merchant: bool,
) -> Result<AuditedHash, sqlx::Error> {
    let id: Uuid = row.try_get("id")?;
    let code: String = row.try_get("code")?;
    let version: i32 = row.try_get("version")?;
    let stored: Option<String> = row.try_get("spec_sha256")?;
    let spec_json: Value = row.try_get("spec_json")?;
    let merchant_id = if with_merchant {
        Some(row.try_get("merchant_id")?)
    } else {
        None
    };
    Ok(AuditedHash {
        id,
        code,
        version,
        merchant_id,
        stored,
        computed: pg_report_engine::spec_hash(&spec_json),
    })
}

async fn audit_staff(
    pool: &PgPool,
    table: &str,
    code: Option<&str>,
) -> Result<Vec<AuditedHash>, sqlx::Error> {
    let sql = format!(
        "SELECT id, code, version, spec_sha256, spec_json \
           FROM {table} \
          WHERE ($1::text IS NULL OR code = $1) \
          ORDER BY code, version"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(code)
        .fetch_all(pool)
        .await?;
    rows.iter().map(|row| decode_row(row, false)).collect()
}

async fn audit_merchant(
    pool: &PgPool,
    code: Option<&str>,
) -> Result<Vec<AuditedHash>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, merchant_id, code, version, spec_sha256, spec_json \
           FROM merchant_report_specs \
          WHERE ($1::text IS NULL OR code = $1) \
          ORDER BY code, merchant_id, version",
    )
    .bind(code)
    .fetch_all(pool)
    .await?;
    rows.iter().map(|row| decode_row(row, true)).collect()
}

/// Recompute the stored hashes for the report, chrome and merchant-report tables.
///
/// `limit` is clamped to `1..=MAX_AUDIT_LIMIT`; it only caps the returned mismatch rows.
///
/// # Errors
/// Returns the PostgreSQL error when a table cannot be read (the audit never writes).
pub async fn audit_spec_hashes(
    pool: &PgPool,
    code: Option<&str>,
    limit: usize,
) -> Result<Value, sqlx::Error> {
    let limit = limit.clamp(1, MAX_AUDIT_LIMIT);
    let reports = audit_staff(pool, "report_definition_specs", code).await?;
    let chrome = audit_staff(pool, "report_chrome_specs", code).await?;
    let merchant_reports = audit_merchant(pool, code).await?;
    Ok(json!({
        "reports": summarize(&reports, limit),
        "chrome": summarize(&chrome, limit),
        "merchantReports": summarize(&merchant_reports, limit),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audited(stored: &str, computed: &str) -> AuditedHash {
        AuditedHash {
            id: Uuid::new_v4(),
            code: "daily-volume".to_owned(),
            version: 1,
            merchant_id: None,
            stored: Some(stored.to_owned()),
            computed: computed.to_owned(),
        }
    }

    #[test]
    fn hash_comparison_is_trimmed_and_case_insensitive() {
        let hash = "a".repeat(64);
        assert!(hash_matches(Some(&hash), &hash));
        assert!(hash_matches(
            Some(&format!("  {}  ", hash.to_uppercase())),
            &hash
        ));
        assert!(!hash_matches(Some(""), &hash));
        assert!(!hash_matches(None, &hash));
        assert!(!hash_matches(Some(&"b".repeat(64)), &hash));
    }

    #[test]
    fn summary_counts_every_row_but_caps_the_list() {
        let hash = "a".repeat(64);
        let rows = vec![
            audited(&hash, &hash),
            audited(&"b".repeat(64), &hash),
            audited(&"c".repeat(64), &hash),
        ];
        let summary = summarize(&rows, 1);
        assert_eq!(summary["checked"], 3);
        assert_eq!(summary["matched"], 1);
        assert_eq!(summary["mismatchCount"], 2);
        assert_eq!(summary["limit"], 1);
        assert_eq!(summary["truncated"], true);
        assert_eq!(summary["mismatched"].as_array().map(Vec::len), Some(1));
        let full = summarize(&rows, 10);
        assert_eq!(full["truncated"], false);
        assert_eq!(full["mismatched"].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn a_merchant_mismatch_carries_the_tenant_id() {
        let row = AuditedHash {
            id: Uuid::nil(),
            code: "merchant-daily".to_owned(),
            version: 4,
            merchant_id: Some(Uuid::nil()),
            stored: Some("0".repeat(64)),
            computed: "1".repeat(64),
        };
        assert!(!row.matches());
        let wire = row.to_json();
        assert_eq!(wire["merchantId"], Uuid::nil().to_string());
        assert_eq!(wire["version"], 4);
    }
}
