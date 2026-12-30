//! The posting pipeline: entry, account resolution, semantic validation, shard reservation,
//! journal lines, daily balance projection, and optional outbox.
//!
//! Pipeline order:
//!
//! 1. `validate_template` (amounts > 0, Σdebit = Σcredit) — runs once;
//! 2. resolve and semantically validate every GL account in one set-based batch (explicit pin,
//!    context override, strict scoped lookup, or global fallback) — verifying type, owner,
//!    gateway/env/credential scope, currency, lifecycle status, and wallet binding;
//! 3. compute the order-independent resolved payload hash (including exact `gl_account_id` per
//!    line) and insert `journal_entries ... ON CONFLICT (ref_type, ref_id) DO NOTHING RETURNING`;
//!    on replay, accept matching resolved hash (or legacy template hash whose stored journal lines
//!    match the exact resolved `(gl_account_id, direction, amount)` multiset), else return
//!    [`LedgerError::IdempotencyPayloadMismatch`];
//! 4. route each line to its shard using the DB-authoritative `account_type` (`fnv1a(refId) % width`;
//!    wallet debits to shard 0);
//! 5. fold per `(account, shard)`, sorted, one `INSERT ... SELECT FROM unnest(...) ON CONFLICT DO
//!    UPDATE` that adds the signed delta and line count to `line_seq` and returns high-water marks;
//! 6. insert the lines with `shard_seq = high_water - n + j` in one `unnest` statement and v7 ids;
//! 7. update `rm_ledger_daily_balances` inline in the same transaction (caching `to_regclass` on
//!    `AccountCache` so steady-state postings avoid the extra round trip);
//! 8. optionally emit `ledger.entry_posted`.
//!
//! Everything runs on the caller's transaction: the poster never begins or commits one.

#![forbid(unsafe_code)]

use chrono::NaiveDateTime;
use pg_domain_ledger::{
    assign_sequences, fold_lines, route_validated_lines, validate_template, Direction, LineRoute,
    MinorUnits4, ShardFold, ValidatedLine,
};
use rust_decimal::Decimal;
use smallvec::SmallVec;
use sqlx::{FromRow, PgConnection, Row};
use uuid::Uuid;

/// Stack capacity for typical double-entry postings (2..=8 lines) before spilling to the heap.
const INLINE_LINES: usize = 8;
/// Upper line count for the contiguous sorted-insert daily-balance fold before falling back to
/// `BTreeMap` to preserve `O(n log n)` scaling on large batch postings.
const SMALL_DAILY_FOLD_THRESHOLD: usize = 32;
/// Linear-scan cutoff over sorted `folds` before switching to `binary_search_by_key`.
const LINEAR_FOLD_LOOKUP_THRESHOLD: usize = 16;

use crate::accounts::{resolve_and_validate_accounts, AccountCache};
use crate::error::LedgerError;
use crate::template::{check_ledger_raw_sql, money4, JournalTemplate, PostContext, PostOptions};

pub use crate::accounts::ACCOUNT_CACHE_MAX_ENTRIES;
pub use crate::accounts::ACCOUNT_CACHE_TTL;

/// `journal_entries` as the poster returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub id: Uuid,
    pub ref_type: String,
    pub ref_id: String,
    pub description: String,
    /// `timestamp(3)` without time zone, UTC by convention (the pool pins `timezone=UTC`).
    pub created_at: NaiveDateTime,
}

/// One posted `journal_lines` row.
#[derive(Debug, Clone, PartialEq)]
pub struct JournalLine {
    pub id: Uuid,
    pub entry_id: Uuid,
    pub gl_account_id: Uuid,
    pub direction: Direction,
    pub amount: Decimal,
    pub shard_id: i32,
    pub shard_seq: i64,
}

/// Result of [`post_entry`].
#[derive(Debug, Clone, PartialEq)]
pub struct PostResult {
    pub entry: JournalEntry,
    pub lines: Vec<JournalLine>,
    /// `true` when this call inserted the entry and its lines.
    pub created: bool,
    /// `true` when the reference was already posted with matching economic semantics.
    pub idempotent: bool,
}

/// `LEDGER_RAW_SQL=false` is refused once per process; every later post reuses the answer.
static RAW_SQL_ALLOWED: OnceLock<bool> = OnceLock::new();

fn ensure_raw_sql_enabled() -> Result<(), LedgerError> {
    let allowed = *RAW_SQL_ALLOWED.get_or_init(|| {
        let value = std::env::var("LEDGER_RAW_SQL").ok();
        check_ledger_raw_sql(value.as_deref()).is_ok()
    });
    if allowed {
        Ok(())
    } else {
        Err(LedgerError::RawSqlDisabled)
    }
}

const ENTRY_INSERT: &str =
    "INSERT INTO journal_entries (id, updated_at, ref_type, ref_id, description, payload_hash) \
     VALUES ($1, now(), $2::\"JournalRefType\", $3, $4, $5) \
     ON CONFLICT (ref_type, ref_id) DO NOTHING \
     RETURNING id, created_at, description, payload_hash";

const ENTRY_SELECT: &str = "SELECT id, created_at, description, payload_hash FROM journal_entries \
     WHERE ref_type = $1::\"JournalRefType\" AND ref_id = $2 LIMIT 1";

const SHARD_UPSERT: &str = "INSERT INTO gl_account_shards AS s \
       (gl_account_id, shard_id, current_balance, line_seq, updated_at) \
     SELECT t.gl_account_id, t.shard_id, t.delta, t.n, now() \
       FROM unnest($1::uuid[], $2::smallint[], $3::numeric[], $4::bigint[]) AS t(gl_account_id, shard_id, delta, n) \
      ORDER BY t.gl_account_id, t.shard_id \
     ON CONFLICT (gl_account_id, shard_id) DO UPDATE SET \
       current_balance = s.current_balance + EXCLUDED.current_balance, \
       line_seq = s.line_seq + EXCLUDED.line_seq, \
       updated_at = now() \
     RETURNING s.gl_account_id, s.shard_id, s.line_seq";

const LINE_INSERT: &str = "INSERT INTO journal_lines \
       (id, updated_at, entry_id, gl_account_id, direction, amount, shard_id, shard_seq) \
     SELECT t.id, now(), $1::uuid, t.account_id, t.direction::\"JournalDirection\", t.amount, t.shard_id, t.shard_seq \
       FROM unnest($2::uuid[], $3::uuid[], $4::text[], $5::numeric[], $6::smallint[], $7::bigint[]) \
            AS t(id, account_id, direction, amount, shard_id, shard_seq)";

const OUTBOX_INSERT: &str =
    "INSERT INTO outbox_events (topic, aggregate_type, aggregate_id, merchant_id, payload_json) \
     VALUES ($1, $2, $3, NULL, $4::jsonb)";

#[derive(Debug, Clone, FromRow)]
struct EntryRow {
    id: Uuid,
    created_at: NaiveDateTime,
    description: String,
    payload_hash: Option<String>,
}

/// Deterministic SHA-256 hex digest of the legacy posting template (kept for compatibility
/// verification against entries written before resolved-account hashing).
#[must_use]
pub fn canonical_template_hash(template: &JournalTemplate) -> String {
    let normalized_currency = template.currency.trim().to_ascii_uppercase();
    canonical_template_hash_with_currency(template, &normalized_currency)
}

use std::sync::OnceLock;

/// Deterministic, order-independent SHA-256 hex digest over the economically relevant fields and
/// **exact resolved `gl_account_id`s** of every line.
///
/// Streams the canonical JSON encoding directly into `Sha256` with stack-formatted UUIDs and
/// fixed-4 amounts, producing byte-for-byte identical output to the `serde_json::to_vec` schema
/// without per-line temporary heap allocations.
#[must_use]
pub fn canonical_resolved_hash(
    template: &JournalTemplate,
    resolved_account_ids: &[Uuid],
) -> String {
    use sha2::{Digest, Sha256};

    struct Sha256Writer<'a>(&'a mut Sha256);

    impl std::io::Write for Sha256Writer<'_> {
        #[inline]
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }

        #[inline]
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[inline]
    fn write_json_str(hasher: &mut Sha256, value: &str) {
        let bytes = value.as_bytes();
        // Fast path: JSON needs no escaping when there are no quotes, backslashes, or control bytes.
        if bytes.iter().all(|&b| b >= 0x20 && b != b'"' && b != b'\\') {
            hasher.update(*b"\"");
            hasher.update(bytes);
            hasher.update(*b"\"");
        } else {
            let _ = serde_json::to_writer(Sha256Writer(hasher), value);
        }
    }

    #[derive(Eq)]
    enum AmountText {
        Stack { buf: [u8; 24], start: u8 },
        Heap(String),
    }

    impl AmountText {
        #[inline]
        fn as_bytes(&self) -> &[u8] {
            match self {
                Self::Stack { buf, start } => &buf[usize::from(*start)..],
                Self::Heap(text) => text.as_bytes(),
            }
        }
    }

    impl PartialEq for AmountText {
        fn eq(&self, other: &Self) -> bool {
            self.as_bytes() == other.as_bytes()
        }
    }

    impl PartialOrd for AmountText {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for AmountText {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            // Matches historical `String` ordering (lexicographical ASCII, e.g. "10.0000" < "2.0000").
            self.as_bytes().cmp(other.as_bytes())
        }
    }

    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    struct ResolvedHashLine {
        // Lowercase hyphenated UUID strings sort identically to raw 16-byte UUID order because
        // hex digits preserve order and hyphens occupy fixed indices.
        gl_account_id: [u8; 16],
        direction: &'static str,
        amount: AmountText,
    }

    let mut lines: SmallVec<[ResolvedHashLine; INLINE_LINES]> =
        SmallVec::with_capacity(template.lines.len().min(resolved_account_ids.len()));
    for (line, account_id) in template.lines.iter().zip(resolved_account_ids) {
        let amount = if let Some(minor) = MinorUnits4::try_from_decimal_round_half_up(line.amount) {
            let mut buf = [0u8; 24];
            let start = minor.write_fixed_4_ascii(&mut buf);
            AmountText::Stack {
                buf,
                start: start as u8,
            }
        } else {
            AmountText::Heap(pg_types::Money4::new(money4(line.amount)).to_fixed_4())
        };
        lines.push(ResolvedHashLine {
            gl_account_id: *account_id.as_bytes(),
            direction: line.direction.as_str(),
            amount,
        });
    }
    lines.sort();

    let mut hasher = Sha256::new();
    hasher.update(br#"{"version":2,"ref_type":"#);
    write_json_str(&mut hasher, template.ref_type.trim());
    hasher.update(br#","ref_id":"#);
    write_json_str(&mut hasher, template.ref_id.trim());
    hasher.update(br#","currency":"#);
    let trimmed_currency = template.currency.trim();
    if trimmed_currency.is_ascii() && trimmed_currency.len() <= 64 {
        let mut upper_buf = [0u8; 64];
        for (dst, &src) in upper_buf.iter_mut().zip(trimmed_currency.as_bytes()) {
            *dst = src.to_ascii_uppercase();
        }
        let upper = std::str::from_utf8(&upper_buf[..trimmed_currency.len()])
            .expect("ASCII uppercase bytes remain valid UTF-8");
        write_json_str(&mut hasher, upper);
    } else {
        let upper = trimmed_currency.to_ascii_uppercase();
        write_json_str(&mut hasher, &upper);
    }
    hasher.update(br#","lines":["#);
    let mut uuid_buf = [0u8; 36];
    let mut line_buf = [0u8; 160];
    for (idx, line) in lines.iter().enumerate() {
        let uuid_str = Uuid::from_bytes(line.gl_account_id)
            .hyphenated()
            .encode_lower(&mut uuid_buf);
        let dir_bytes = line.direction.as_bytes();
        let amt_bytes = line.amount.as_bytes();
        let prefix = if idx > 0 {
            br#",{"gl_account_id":""#.as_slice()
        } else {
            br#"{"gl_account_id":""#.as_slice()
        };
        let mid1 = br#"","direction":""#;
        let mid2 = br#"","amount":""#;
        let suffix = br#""}"#;
        let total = prefix.len()
            + uuid_str.len()
            + mid1.len()
            + dir_bytes.len()
            + mid2.len()
            + amt_bytes.len()
            + suffix.len();
        if total <= line_buf.len() {
            let mut pos = 0;
            for part in [
                prefix,
                uuid_str.as_bytes(),
                mid1,
                dir_bytes,
                mid2,
                amt_bytes,
                suffix,
            ] {
                line_buf[pos..pos + part.len()].copy_from_slice(part);
                pos += part.len();
            }
            hasher.update(&line_buf[..pos]);
        } else {
            for part in [
                prefix,
                uuid_str.as_bytes(),
                mid1,
                dir_bytes,
                mid2,
                amt_bytes,
                suffix,
            ] {
                hasher.update(part);
            }
        }
    }
    hasher.update(b"]}");
    hex::encode(hasher.finalize())
}

fn canonical_template_hash_with_currency(
    template: &JournalTemplate,
    normalized_currency: &str,
) -> String {
    use sha2::{Digest, Sha256};

    #[derive(serde::Serialize)]
    struct CanonicalLine<'a> {
        account_type: &'static str,
        account_id: Option<String>,
        owner_id: Option<&'a str>,
        gateway_id: Option<String>,
        credential_set_id: Option<String>,
        env: Option<String>,
        currency: Option<String>,
        direction: &'static str,
        amount: String,
    }

    #[derive(serde::Serialize)]
    struct CanonicalPayload<'a> {
        ref_type: &'a str,
        ref_id: &'a str,
        currency: &'a str,
        lines: Vec<CanonicalLine<'a>>,
    }

    let lines = template
        .lines
        .iter()
        .map(|line| CanonicalLine {
            account_type: line.account.account_type.as_str(),
            account_id: line.account.account_id.map(|id| id.to_string()),
            owner_id: line
                .account
                .owner_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty()),
            gateway_id: line.account.gateway_id.map(|id| id.to_string()),
            credential_set_id: line.account.credential_set_id.map(|id| id.to_string()),
            env: line
                .account
                .env
                .as_deref()
                .map(|value| value.trim().to_ascii_uppercase())
                .filter(|value| !value.is_empty()),
            currency: line
                .account
                .currency
                .as_deref()
                .map(|value| value.trim().to_ascii_uppercase())
                .filter(|value| !value.is_empty()),
            direction: line.direction.as_str(),
            amount: pg_types::Money4::new(money4(line.amount)).to_fixed_4(),
        })
        .collect();
    let payload = CanonicalPayload {
        ref_type: &template.ref_type,
        ref_id: &template.ref_id,
        currency: normalized_currency,
        lines,
    };
    let encoded = serde_json::to_vec(&payload).unwrap_or_default();
    hex::encode(Sha256::digest(encoded.as_slice()))
}

#[derive(Debug, Clone, FromRow)]
struct ShardRow {
    gl_account_id: Uuid,
    shard_id: i16,
    line_seq: i64,
}

/// Posts one journal template on the caller's transaction.
pub async fn post_entry(
    conn: &mut PgConnection,
    template: &JournalTemplate,
    options: &PostOptions<'_>,
) -> Result<PostResult, LedgerError> {
    ensure_raw_sql_enabled()?;

    // Steps 1 & 2: validate template once, then resolve and semantically validate every GL account.
    let (lines, normalized_currency) = routed_lines(conn, template, options).await?;
    let resolved_ids: SmallVec<[Uuid; INLINE_LINES]> =
        lines.iter().map(|line| line.gl_account_id).collect();
    let resolved_hash = canonical_resolved_hash(template, &resolved_ids);

    // Step 3: insert the entry with the exact resolved payload hash, or inspect the existing row.
    let entry_id = Uuid::now_v7();
    let inserted = sqlx::query_as::<_, EntryRow>(ENTRY_INSERT)
        .bind(entry_id)
        .bind(&template.ref_type)
        .bind(&template.ref_id)
        .bind(&template.description)
        .bind(&resolved_hash)
        .fetch_optional(&mut *conn)
        .await?;
    let entry = match inserted {
        Some(row) => JournalEntry {
            id: row.id,
            ref_type: template.ref_type.clone(),
            ref_id: template.ref_id.clone(),
            description: row.description,
            created_at: row.created_at,
        },
        None => {
            let existing = sqlx::query_as::<_, EntryRow>(ENTRY_SELECT)
                .bind(&template.ref_type)
                .bind(&template.ref_id)
                .fetch_optional(&mut *conn)
                .await?
                .ok_or(LedgerError::EntryConflict)?;
            verify_replay_matches(
                conn,
                &existing,
                template,
                &normalized_currency,
                &resolved_hash,
                &lines,
            )
            .await?;
            return Ok(PostResult {
                entry: JournalEntry {
                    id: existing.id,
                    ref_type: template.ref_type.clone(),
                    ref_id: template.ref_id.clone(),
                    description: existing.description,
                    created_at: existing.created_at,
                },
                lines: Vec::new(),
                created: false,
                idempotent: true,
            });
        }
    };

    // Step 4: fold per (account, shard), sorted, and reserve gapless shard sequences in one query.
    let folds = fold_lines(&lines);
    let high_waters = bump_shards(conn, &folds).await?;

    // Step 5: assign shard_seq = high_water - n + j and bulk-insert lines without heap HashMaps.
    let mut ordinals: SmallVec<[usize; INLINE_LINES]> = SmallVec::from_elem(0, folds.len());
    let mut rows: Vec<PendingLine> = Vec::with_capacity(lines.len());
    for line in &lines {
        let fold_idx = find_fold_index(&folds, line.gl_account_id, line.shard_id).ok_or(
            LedgerError::SequenceNotReserved {
                gl_account_id: line.gl_account_id,
                shard_id: line.shard_id as i32,
            },
        )?;
        let top = high_waters[fold_idx].ok_or(LedgerError::SequenceNotReserved {
            gl_account_id: line.gl_account_id,
            shard_id: line.shard_id as i32,
        })?;
        let count = folds[fold_idx].line_count;
        ordinals[fold_idx] += 1;
        let ordinal = ordinals[fold_idx];
        rows.push(PendingLine {
            id: Uuid::now_v7(),
            gl_account_id: line.gl_account_id,
            direction: line.direction,
            amount: money4(line.amount),
            shard_id: line.shard_id as i32,
            shard_seq: assign_sequences(top, count, ordinal),
        });
    }
    insert_lines(conn, entry.id, &rows).await?;

    // Step 6: same-transaction daily balance projection (probing `to_regclass` once per cache).
    let daily_deltas = fold_daily_balance_deltas(&rows);
    crate::projection::apply_entry_deltas_with_cache(
        conn,
        entry.created_at.date(),
        &normalized_currency,
        &daily_deltas,
        options.cache,
    )
    .await?;

    // Step 7: optional transactional outbox row.
    if options.emit_outbox {
        enqueue_entry_posted(conn, &entry).await?;
    }

    let entry_id = entry.id;
    Ok(PostResult {
        entry,
        lines: rows
            .into_iter()
            .map(|row| JournalLine {
                id: row.id,
                entry_id,
                gl_account_id: row.gl_account_id,
                direction: row.direction,
                amount: row.amount,
                shard_id: row.shard_id,
                shard_seq: row.shard_seq,
            })
            .collect(),
        created: true,
        idempotent: false,
    })
}

/// Verifies an existing entry on idempotent conflict against the new posting.
///
/// Exact match on `canonical_resolved_hash` passes immediately without touching `journal_lines`.
/// If the stored hash differs (for example, a legacy row written before resolved-account hashing
/// or with `account_id: None`), we compare the actual stored `journal_lines` multiset
/// `(gl_account_id, direction, amount)` within the partition-pruned `created_at ± 5m` window.
/// Any difference in account, direction, or amount returns [`LedgerError::IdempotencyPayloadMismatch`].
async fn verify_replay_matches(
    conn: &mut PgConnection,
    existing: &EntryRow,
    template: &JournalTemplate,
    normalized_currency: &str,
    resolved_hash: &str,
    intended_lines: &[ValidatedLine],
) -> Result<(), LedgerError> {
    if existing.payload_hash.as_deref() == Some(resolved_hash) {
        return Ok(());
    }
    let Some(existing_hash) = existing.payload_hash.as_deref() else {
        // Legacy entry without payload_hash: still reject if stored lines disagree economically.
        return verify_existing_lines_match(conn, existing, intended_lines).await;
    };
    let legacy_hash = canonical_template_hash_with_currency(template, normalized_currency);
    if existing_hash == legacy_hash {
        return verify_existing_lines_match(conn, existing, intended_lines).await;
    }
    // Historical rows written when `adapters/ledger.rs` omitted `selector.account_id` match
    // neither `resolved_hash` nor the pinned `legacy_hash`. Compare lines so a legitimately
    // routed single-wallet retry still succeeds while a misdirected historical payment fails
    // closed with `IdempotencyPayloadMismatch`!
    let mut unpinned_legacy = template.clone();
    for line in &mut unpinned_legacy.lines {
        line.account.account_id = None;
    }
    let unpinned_hash =
        canonical_template_hash_with_currency(&unpinned_legacy, normalized_currency);
    if existing_hash == unpinned_hash {
        return verify_existing_lines_match(conn, existing, intended_lines).await;
    }
    Err(LedgerError::IdempotencyPayloadMismatch)
}

async fn verify_existing_lines_match(
    conn: &mut PgConnection,
    existing: &EntryRow,
    intended_lines: &[ValidatedLine],
) -> Result<(), LedgerError> {
    let margin = chrono::Duration::minutes(crate::reads::ENTRY_LINE_MARGIN_MINUTES);
    let rows: Vec<(Uuid, String, Decimal)> = sqlx::query_as(
        "SELECT gl_account_id, direction::text, amount FROM journal_lines \
         WHERE entry_id = $1::uuid AND created_at >= $2 AND created_at <= $3",
    )
    .bind(existing.id)
    .bind(existing.created_at - margin)
    .bind(existing.created_at + margin)
    .fetch_all(&mut *conn)
    .await?;
    let mut actual: Vec<(Uuid, String, Decimal)> = rows
        .into_iter()
        .map(|(id, dir, amt)| (id, dir, money4(amt)))
        .collect();
    actual.sort();
    let mut expected: Vec<(Uuid, String, Decimal)> = intended_lines
        .iter()
        .map(|line| {
            (
                line.gl_account_id,
                line.direction.as_str().to_owned(),
                money4(line.amount),
            )
        })
        .collect();
    expected.sort();
    if actual == expected {
        Ok(())
    } else {
        Err(LedgerError::IdempotencyPayloadMismatch)
    }
}

struct PendingLine {
    id: Uuid,
    gl_account_id: Uuid,
    direction: Direction,
    amount: Decimal,
    shard_id: i32,
    shard_seq: i64,
}

/// Validates, resolves, semantically checks, and routes template lines in one pass.
async fn routed_lines(
    conn: &mut PgConnection,
    template: &JournalTemplate,
    options: &PostOptions<'_>,
) -> Result<(Vec<ValidatedLine>, String), LedgerError> {
    let mut validated = validate_template(&template.to_unresolved_domain_template())?;
    if validated.lines.len() != template.lines.len() {
        return Err(LedgerError::TemplateLineMismatch);
    }
    let normalized_currency = template.currency.trim().to_ascii_uppercase();
    if options.require_currency && normalized_currency.is_empty() {
        return Err(LedgerError::MissingCurrency);
    }
    let resolved = resolve_and_validate_accounts(conn, template, options).await?;
    // Route using the DB-authoritative `account_type`, never trusting caller selector labels.
    let routes: Vec<LineRoute> = resolved
        .iter()
        .map(|account| LineRoute {
            account_type: account.account_type,
            shard_count: account.shard_count,
        })
        .collect();
    route_validated_lines(&mut validated, &routes)?;
    for (line, account) in validated.lines.iter_mut().zip(&resolved) {
        line.gl_account_id = account.id;
    }
    Ok((validated.lines, normalized_currency))
}

#[inline]
fn find_fold_index(folds: &[ShardFold], gl_account_id: Uuid, shard_id: u32) -> Option<usize> {
    if folds.len() <= LINEAR_FOLD_LOOKUP_THRESHOLD {
        folds
            .iter()
            .position(|fold| fold.gl_account_id == gl_account_id && fold.shard_id == shard_id)
    } else {
        folds
            .binary_search_by_key(&(gl_account_id, shard_id), |fold| {
                (fold.gl_account_id, fold.shard_id)
            })
            .ok()
    }
}

fn fold_daily_balance_deltas(
    rows: &[PendingLine],
) -> SmallVec<[crate::projection::DailyBalanceDelta; INLINE_LINES]> {
    let mut out: SmallVec<[crate::projection::DailyBalanceDelta; INLINE_LINES]> = SmallVec::new();
    if rows.is_empty() {
        return out;
    }
    if rows.len() <= SMALL_DAILY_FOLD_THRESHOLD {
        for row in rows {
            let shard_id = row.shard_id as i16;
            let key = (row.gl_account_id, shard_id);
            let mut idx = 0;
            let mut found = false;
            while idx < out.len() {
                let entry = &mut out[idx];
                let entry_key = (entry.gl_account_id, entry.shard_id);
                if entry_key == key {
                    match row.direction {
                        Direction::Debit => {
                            entry.debit_total += row.amount;
                            entry.net_balance += row.amount;
                        }
                        Direction::Credit => {
                            entry.credit_total += row.amount;
                            entry.net_balance -= row.amount;
                        }
                    }
                    entry.line_count += 1;
                    found = true;
                    break;
                }
                if entry_key > key {
                    break;
                }
                idx += 1;
            }
            if !found {
                let (debit_total, credit_total, net_balance) = match row.direction {
                    Direction::Debit => (row.amount, Decimal::ZERO, row.amount),
                    Direction::Credit => (Decimal::ZERO, row.amount, -row.amount),
                };
                out.insert(
                    idx,
                    crate::projection::DailyBalanceDelta {
                        gl_account_id: row.gl_account_id,
                        shard_id,
                        debit_total,
                        credit_total,
                        net_balance,
                        line_count: 1,
                    },
                );
            }
        }
        return out;
    }

    let mut map: std::collections::BTreeMap<(Uuid, i16), crate::projection::DailyBalanceDelta> =
        std::collections::BTreeMap::new();
    for row in rows {
        let shard_id = row.shard_id as i16;
        let entry = map.entry((row.gl_account_id, shard_id)).or_insert(
            crate::projection::DailyBalanceDelta {
                gl_account_id: row.gl_account_id,
                shard_id,
                debit_total: Decimal::ZERO,
                credit_total: Decimal::ZERO,
                net_balance: Decimal::ZERO,
                line_count: 0,
            },
        );
        match row.direction {
            Direction::Debit => {
                entry.debit_total += row.amount;
                entry.net_balance += row.amount;
            }
            Direction::Credit => {
                entry.credit_total += row.amount;
                entry.net_balance -= row.amount;
            }
        }
        entry.line_count += 1;
    }
    out.extend(map.into_values());
    out
}

async fn bump_shards(
    conn: &mut PgConnection,
    folds: &[ShardFold],
) -> Result<SmallVec<[Option<i64>; INLINE_LINES]>, LedgerError> {
    if folds.is_empty() {
        return Ok(SmallVec::new());
    }
    let mut account_ids: SmallVec<[Uuid; INLINE_LINES]> = SmallVec::with_capacity(folds.len());
    let mut shard_ids: SmallVec<[i16; INLINE_LINES]> = SmallVec::with_capacity(folds.len());
    let mut deltas: SmallVec<[Decimal; INLINE_LINES]> = SmallVec::with_capacity(folds.len());
    let mut counts: SmallVec<[i64; INLINE_LINES]> = SmallVec::with_capacity(folds.len());
    for fold in folds {
        account_ids.push(fold.gl_account_id);
        shard_ids.push(fold.shard_id as i16);
        deltas.push(money4(fold.delta));
        counts.push(fold.line_count);
    }
    let rows = sqlx::query_as::<_, ShardRow>(SHARD_UPSERT)
        .bind(account_ids.as_slice())
        .bind(shard_ids.as_slice())
        .bind(deltas.as_slice())
        .bind(counts.as_slice())
        .fetch_all(&mut *conn)
        .await?;
    // Match RETURNING rows back by `(gl_account_id, shard_id)` rather than assuming positional order.
    let mut high_waters: SmallVec<[Option<i64>; INLINE_LINES]> =
        SmallVec::from_elem(None, folds.len());
    for row in rows {
        if let Ok(shard_id) = u32::try_from(row.shard_id) {
            if let Some(idx) = find_fold_index(folds, row.gl_account_id, shard_id) {
                high_waters[idx] = Some(row.line_seq);
            }
        }
    }
    Ok(high_waters)
}

async fn insert_lines(
    conn: &mut PgConnection,
    entry_id: Uuid,
    rows: &[PendingLine],
) -> Result<(), LedgerError> {
    if rows.is_empty() {
        return Ok(());
    }
    let n = rows.len();
    let mut ids: SmallVec<[Uuid; INLINE_LINES]> = SmallVec::with_capacity(n);
    let mut accounts: SmallVec<[Uuid; INLINE_LINES]> = SmallVec::with_capacity(n);
    let mut directions: SmallVec<[&'static str; INLINE_LINES]> = SmallVec::with_capacity(n);
    let mut amounts: SmallVec<[Decimal; INLINE_LINES]> = SmallVec::with_capacity(n);
    let mut shard_ids: SmallVec<[i16; INLINE_LINES]> = SmallVec::with_capacity(n);
    let mut shard_seqs: SmallVec<[i64; INLINE_LINES]> = SmallVec::with_capacity(n);
    for row in rows {
        ids.push(row.id);
        accounts.push(row.gl_account_id);
        directions.push(row.direction.as_str());
        amounts.push(row.amount);
        shard_ids.push(row.shard_id as i16);
        shard_seqs.push(row.shard_seq);
    }
    sqlx::query(LINE_INSERT)
        .bind(entry_id)
        .bind(ids.as_slice())
        .bind(accounts.as_slice())
        .bind(directions.as_slice())
        .bind(amounts.as_slice())
        .bind(shard_ids.as_slice())
        .bind(shard_seqs.as_slice())
        .execute(&mut *conn)
        .await?;
    Ok(())
}

async fn enqueue_entry_posted(
    conn: &mut PgConnection,
    entry: &JournalEntry,
) -> Result<(), LedgerError> {
    #[derive(serde::Serialize)]
    struct EntryPostedPayload<'a> {
        #[serde(rename = "entryId")]
        entry_id: &'a str,
        #[serde(rename = "refType")]
        ref_type: &'a str,
        #[serde(rename = "refId")]
        ref_id: &'a str,
    }

    let mut id_buf = [0u8; 36];
    let entry_id: &str = entry.id.hyphenated().encode_lower(&mut id_buf);
    let payload = EntryPostedPayload {
        entry_id,
        ref_type: &entry.ref_type,
        ref_id: &entry.ref_id,
    };
    let payload_json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
    sqlx::query(OUTBOX_INSERT)
        .bind("ledger.entry_posted")
        .bind("JOURNAL_ENTRY")
        .bind(entry_id)
        .bind(payload_json)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Cash-out lock helpers
// ---------------------------------------------------------------------------------------------

pub async fn acquire_wallet_advisory_lock(
    conn: &mut PgConnection,
    gl_account_id: Uuid,
) -> Result<(), LedgerError> {
    sqlx::query("SELECT 1 FROM (SELECT pg_advisory_xact_lock(hashtextextended($1, 0))) AS l")
        .bind(format!("wallet-balance:{gl_account_id}"))
        .fetch_optional(&mut *conn)
        .await?;
    Ok(())
}

pub async fn wallet_ledger_balance(
    conn: &mut PgConnection,
    gl_account_id: Uuid,
) -> Result<Decimal, LedgerError> {
    let total: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(s.current_balance), 0) \
           FROM gl_account_shards s \
           JOIN gl_accounts g ON g.id = s.gl_account_id \
          WHERE s.gl_account_id = $1::uuid AND g.account_type = 'MERCHANT_WALLET'",
    )
    .bind(gl_account_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(if total.is_zero() {
        Decimal::ZERO
    } else {
        -total
    })
}

pub async fn lock_wallet_ledger_balance(
    conn: &mut PgConnection,
    gl_account_id: Uuid,
) -> Result<Decimal, LedgerError> {
    acquire_wallet_advisory_lock(conn, gl_account_id).await?;
    wallet_ledger_balance(conn, gl_account_id).await
}

pub async fn lock_shards_for(
    conn: &mut PgConnection,
    template: &JournalTemplate,
    context: &PostContext,
    cache: Option<&AccountCache>,
) -> Result<(), LedgerError> {
    let mut options = PostOptions::new(context.clone());
    options.cache = cache;
    let (lines, _) = routed_lines(conn, template, &options).await?;
    lock_shard_targets(conn, &fold_lines(&lines)).await
}

pub async fn lock_shards_for_many(
    conn: &mut PgConnection,
    postings: &[(&JournalTemplate, &PostContext)],
    cache: Option<&AccountCache>,
) -> Result<(), LedgerError> {
    let mut lines: Vec<ValidatedLine> = Vec::new();
    for (template, context) in postings {
        let mut options = PostOptions::new((*context).clone());
        options.cache = cache;
        let (routed, _) = routed_lines(conn, template, &options).await?;
        lines.extend(routed);
    }
    lock_shard_targets(conn, &fold_lines(&lines)).await
}

async fn lock_shard_targets(
    conn: &mut PgConnection,
    folds: &[ShardFold],
) -> Result<(), LedgerError> {
    if folds.is_empty() {
        return Ok(());
    }
    let account_ids: Vec<Uuid> = folds.iter().map(|fold| fold.gl_account_id).collect();
    let shard_ids: Vec<i16> = folds.iter().map(|fold| fold.shard_id as i16).collect();
    sqlx::query(
        "SELECT 1 FROM gl_account_shards s \
         WHERE (s.gl_account_id, s.shard_id) IN (\
           SELECT t.gl_account_id, t.shard_id FROM unnest($1::uuid[], $2::smallint[]) AS t(gl_account_id, shard_id)) \
         ORDER BY s.gl_account_id, s.shard_id \
         FOR UPDATE",
    )
    .bind(account_ids.as_slice())
    .bind(shard_ids.as_slice())
    .fetch_all(&mut *conn)
    .await?;
    Ok(())
}

/// Reads the `created_at` of an entry.
pub async fn entry_created_at(
    conn: &mut PgConnection,
    entry_id: Uuid,
) -> Result<Option<NaiveDateTime>, LedgerError> {
    let row = sqlx::query("SELECT created_at FROM journal_entries WHERE id = $1::uuid")
        .bind(entry_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(row.map(|row| row.get::<NaiveDateTime, _>("created_at")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::AccountSelector;
    use pg_domain_ledger::AccountType;
    use std::str::FromStr;

    fn dec(raw: &str) -> Decimal {
        Decimal::from_str(raw).expect("decimal")
    }

    #[test]
    fn raw_sql_guard_is_allowed_without_the_env_var() {
        if std::env::var("LEDGER_RAW_SQL").is_err() {
            assert!(ensure_raw_sql_enabled().is_ok());
        }
    }

    #[test]
    fn a_balanced_template_is_accepted_by_the_domain_rule() {
        let template = JournalTemplate::new("ADJUSTMENT", "ref-1", "balanced", "LYD")
            .with_line(crate::template::LedgerLineTemplate::debit(
                dec("10"),
                AccountSelector::new(AccountType::Treasury),
            ))
            .with_line(crate::template::LedgerLineTemplate::credit(
                dec("10"),
                AccountSelector::new(AccountType::MerchantWallet),
            ));
        assert!(validate_template(&template.to_unresolved_domain_template()).is_ok());
    }

    #[test]
    fn fold_daily_balance_deltas_orders_canonically_and_sums_per_shard() {
        let acc_b = Uuid::from_u128(20);
        let acc_a = Uuid::from_u128(10);
        let rows = vec![
            PendingLine {
                id: Uuid::from_u128(1),
                gl_account_id: acc_b,
                direction: Direction::Credit,
                amount: dec("15.0000"),
                shard_id: 2,
                shard_seq: 1,
            },
            PendingLine {
                id: Uuid::from_u128(2),
                gl_account_id: acc_a,
                direction: Direction::Debit,
                amount: dec("10.0000"),
                shard_id: 1,
                shard_seq: 1,
            },
            PendingLine {
                id: Uuid::from_u128(3),
                gl_account_id: acc_a,
                direction: Direction::Credit,
                amount: dec("2.5000"),
                shard_id: 1,
                shard_seq: 2,
            },
            PendingLine {
                id: Uuid::from_u128(4),
                gl_account_id: acc_a,
                direction: Direction::Debit,
                amount: dec("7.5000"),
                shard_id: 0,
                shard_seq: 1,
            },
        ];

        let deltas = fold_daily_balance_deltas(&rows);
        assert_eq!(deltas.len(), 3);
        assert_eq!((deltas[0].gl_account_id, deltas[0].shard_id), (acc_a, 0));
        assert_eq!(deltas[0].debit_total, dec("7.5000"));
        assert_eq!(deltas[0].line_count, 1);
        assert_eq!((deltas[1].gl_account_id, deltas[1].shard_id), (acc_a, 1));
        assert_eq!(deltas[1].net_balance, dec("7.5000"));
        assert_eq!((deltas[2].gl_account_id, deltas[2].shard_id), (acc_b, 2));
        assert_eq!(deltas[2].net_balance, dec("-15.0000"));
    }

    #[test]
    fn canonical_resolved_hash_distinguishes_resolved_accounts_and_ignores_line_order() {
        let t1 = JournalTemplate::new("ADJUSTMENT", "ref-1", "balanced", "LYD")
            .with_line(crate::template::LedgerLineTemplate::debit(
                dec("10.0000"),
                AccountSelector::new(AccountType::Treasury),
            ))
            .with_line(crate::template::LedgerLineTemplate::credit(
                dec("10.0000"),
                AccountSelector::new(AccountType::MerchantWallet),
            ));
        let t2 = JournalTemplate::new("ADJUSTMENT", "ref-1", "balanced", "lyd")
            .with_line(crate::template::LedgerLineTemplate::credit(
                dec("10.00"),
                AccountSelector::new(AccountType::MerchantWallet),
            ))
            .with_line(crate::template::LedgerLineTemplate::debit(
                dec("10"),
                AccountSelector::new(AccountType::Treasury),
            ));
        let treasury = Uuid::from_u128(1);
        let wallet_a = Uuid::from_u128(2);
        let wallet_b = Uuid::from_u128(3);
        assert_eq!(
            canonical_resolved_hash(&t1, &[treasury, wallet_a]),
            canonical_resolved_hash(&t2, &[wallet_a, treasury])
        );
        assert_ne!(
            canonical_resolved_hash(&t1, &[treasury, wallet_a]),
            canonical_resolved_hash(&t1, &[treasury, wallet_b])
        );
    }

    #[test]
    fn canonical_template_hash_normalizes_scale_currency_and_selector_fields() {
        let first = JournalTemplate::new("ADJUSTMENT", "ref-1", "balanced", "LYD")
            .with_line(crate::template::LedgerLineTemplate::debit(
                dec("10.0000"),
                AccountSelector::new(AccountType::Treasury)
                    .with_env("LIVE")
                    .with_currency("LYD"),
            ))
            .with_line(crate::template::LedgerLineTemplate::credit(
                dec("10.0000"),
                AccountSelector::new(AccountType::MerchantWallet).with_owner("m-1"),
            ));
        let second = JournalTemplate::new("ADJUSTMENT", "ref-1", "balanced", " lyd ")
            .with_line(crate::template::LedgerLineTemplate::debit(
                dec("10.00"),
                AccountSelector::new(AccountType::Treasury)
                    .with_env(" live ")
                    .with_currency("lyd"),
            ))
            .with_line(crate::template::LedgerLineTemplate::credit(
                dec("10"),
                AccountSelector::new(AccountType::MerchantWallet).with_owner(" m-1 "),
            ));
        assert_eq!(
            canonical_template_hash(&first),
            canonical_template_hash(&second)
        );
    }

    #[test]
    fn streaming_canonical_resolved_hash_matches_serde_json_oracle() {
        use sha2::{Digest, Sha256};

        fn oracle(template: &JournalTemplate, resolved_account_ids: &[Uuid]) -> String {
            #[derive(serde::Serialize, PartialEq, Eq, PartialOrd, Ord)]
            struct CanonicalResolvedLine {
                gl_account_id: String,
                direction: &'static str,
                amount: String,
            }

            #[derive(serde::Serialize)]
            struct CanonicalResolvedPayload<'a> {
                version: u8,
                ref_type: &'a str,
                ref_id: &'a str,
                currency: &'a str,
                lines: Vec<CanonicalResolvedLine>,
            }

            let normalized_currency = template.currency.trim().to_ascii_uppercase();
            let mut lines: Vec<CanonicalResolvedLine> = template
                .lines
                .iter()
                .zip(resolved_account_ids)
                .map(|(line, account_id)| CanonicalResolvedLine {
                    gl_account_id: account_id.to_string(),
                    direction: line.direction.as_str(),
                    amount: pg_types::Money4::new(money4(line.amount)).to_fixed_4(),
                })
                .collect();
            lines.sort();

            let payload = CanonicalResolvedPayload {
                version: 2,
                ref_type: template.ref_type.trim(),
                ref_id: template.ref_id.trim(),
                currency: &normalized_currency,
                lines,
            };
            let encoded = serde_json::to_vec(&payload).expect("serialize oracle");
            hex::encode(Sha256::digest(encoded.as_slice()))
        }

        // Special escaping, Unicode, control chars, long currency, rounding midpoints, -0,
        // lexicographic amount ordering ("10.0000" < "2.0000"), and out-of-NUMERIC(18,4) fallback.
        let tricky_cases = [
            ("PAYMENT_ATTEMPT", "ref-\"quoted\"\\slash\n\t\x00", " lyd "),
            ("ADJUSTMENT", "مرجع-دفع-😀", "USD"),
            (
                "  CASH_OUT  ",
                "  spaced-ref  ",
                &format!(" {}", "a".repeat(80)),
            ),
        ];
        let same_acct = Uuid::from_u128(0x0194_5a2b_7c3d_7000_8000_0000_0000_00aa);
        for (ref_type, ref_id, currency) in tricky_cases {
            let tpl = JournalTemplate::new(ref_type, ref_id, "desc", currency)
                .with_line(crate::template::LedgerLineTemplate::debit(
                    dec("2.0000"),
                    AccountSelector::new(AccountType::Treasury),
                ))
                .with_line(crate::template::LedgerLineTemplate::debit(
                    dec("10.0000"),
                    AccountSelector::new(AccountType::Treasury),
                ))
                .with_line(crate::template::LedgerLineTemplate::credit(
                    dec("1.00005"),
                    AccountSelector::new(AccountType::MerchantWallet),
                ))
                .with_line(crate::template::LedgerLineTemplate::credit(
                    dec("-0.0000"),
                    AccountSelector::new(AccountType::PlatformIncome),
                ))
                .with_line(crate::template::LedgerLineTemplate::credit(
                    dec("99999999999999.9999"),
                    AccountSelector::new(AccountType::GatewayClearing),
                ))
                .with_line(crate::template::LedgerLineTemplate::credit(
                    dec("100000000000000.0001"),
                    AccountSelector::new(AccountType::Suspense),
                ));
            let ids = [
                same_acct,
                same_acct,
                Uuid::from_u128(0x0000_0000_0000_0000_0000_0000_0000_00ff),
                Uuid::from_u128(0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff),
                Uuid::from_u128(0x0194_5a2b_7c3d_7000_8000_0000_0000_0001),
                Uuid::from_u128(0x0194_5a2b_7c3d_7000_8000_0000_0000_0002),
            ];
            assert_eq!(
                canonical_resolved_hash(&tpl, &ids),
                oracle(&tpl, &ids),
                "mismatch for ref_type={ref_type:?} ref_id={ref_id:?} currency={currency:?}"
            );
        }

        // Verify spill path (> INLINE_LINES = 8) and 0-line edge case.
        let empty = JournalTemplate::new("ADJ", "empty", "desc", "LYD");
        assert_eq!(canonical_resolved_hash(&empty, &[]), oracle(&empty, &[]));

        let mut big = JournalTemplate::new("SETTLEMENT", "batch-200", "desc", "LYD");
        let mut big_ids = Vec::with_capacity(200);
        for i in 0..200u128 {
            let dir = if i % 2 == 0 {
                Direction::Debit
            } else {
                Direction::Credit
            };
            let amt = Decimal::new((i as i64 + 1) * 123, 2);
            let line = match dir {
                Direction::Debit => crate::template::LedgerLineTemplate::debit(
                    amt,
                    AccountSelector::new(AccountType::Treasury),
                ),
                Direction::Credit => crate::template::LedgerLineTemplate::credit(
                    amt,
                    AccountSelector::new(AccountType::MerchantWallet),
                ),
            };
            big = big.with_line(line);
            big_ids.push(Uuid::from_u128(200 - i));
        }
        assert_eq!(
            canonical_resolved_hash(&big, &big_ids),
            oracle(&big, &big_ids)
        );
    }

    #[test]
    fn fold_daily_balance_deltas_matches_btreemap_oracle_across_sizes() {
        fn oracle(rows: &[PendingLine]) -> Vec<crate::projection::DailyBalanceDelta> {
            let mut map: std::collections::BTreeMap<
                (Uuid, i16),
                crate::projection::DailyBalanceDelta,
            > = std::collections::BTreeMap::new();
            for row in rows {
                let shard_id = row.shard_id as i16;
                let entry = map.entry((row.gl_account_id, shard_id)).or_insert(
                    crate::projection::DailyBalanceDelta {
                        gl_account_id: row.gl_account_id,
                        shard_id,
                        debit_total: Decimal::ZERO,
                        credit_total: Decimal::ZERO,
                        net_balance: Decimal::ZERO,
                        line_count: 0,
                    },
                );
                match row.direction {
                    Direction::Debit => {
                        entry.debit_total += row.amount;
                        entry.net_balance += row.amount;
                    }
                    Direction::Credit => {
                        entry.credit_total += row.amount;
                        entry.net_balance -= row.amount;
                    }
                }
                entry.line_count += 1;
            }
            map.into_values().collect()
        }

        let mut seed: u64 = 0xd1b5_4a32_d192_ed03;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for n in [0, 1, 2, 8, 16, 32, 33, 64] {
            let rows: Vec<PendingLine> = (0..n)
                .map(|i| PendingLine {
                    id: Uuid::from_u128(i as u128),
                    gl_account_id: Uuid::from_u128(u128::from(next() % 5)),
                    direction: if next() & 1 == 0 {
                        Direction::Debit
                    } else {
                        Direction::Credit
                    },
                    amount: Decimal::new((next() % 100_000) as i64 + 1, 4),
                    shard_id: (next() % 4) as i32,
                    shard_seq: i as i64 + 1,
                })
                .collect();
            assert_eq!(
                fold_daily_balance_deltas(&rows).as_slice(),
                oracle(&rows).as_slice(),
                "n={n}"
            );
        }
    }
}
