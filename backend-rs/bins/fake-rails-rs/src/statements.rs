//! Settlement statements (CSV / JSON) and the dependency-free XLSX writer.
//!
//! TS: `api/portal/statements.ts` and `engine/statements/xlsx.ts`. The XLSX is a store-only ZIP with
//! the OOXML parts, byte-compatible in spirit (a single flat sheet). Amount and fee are numeric
//! cells (`Number(line.amount)` in TS), so a spreadsheet can sum them; every other column is an
//! inline string.

#![forbid(unsafe_code)]

use rust_decimal::Decimal;
use serde_json::{json, Value};

use crate::chaos::Prng;
use crate::db::{now_iso, text, uuid_v7, Db};
use crate::error::{ApiError, ApiResult};

pub const SETTLED_STATUSES: [&str; 4] = ["PAID", "SUCCEEDED", "REFUNDED", "PARTIALLY_REFUNDED"];

#[derive(Debug, Clone)]
pub struct StatementLine {
    pub provider_reference: String,
    pub our_reference: String,
    pub amount: String,
    pub fee: String,
    pub currency: String,
    pub status: String,
    pub settled_at: String,
}

impl StatementLine {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "provider_reference": self.provider_reference,
            "our_reference": self.our_reference,
            "amount": self.amount,
            "fee": self.fee,
            "currency": self.currency,
            "status": self.status,
            "settled_at": self.settled_at,
        })
    }
}

fn normalize_window(from: Option<&str>, to: Option<&str>) -> ApiResult<(String, String)> {
    let from = from.map_or_else(
        || {
            (chrono::Utc::now() - chrono::Duration::days(30))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        },
        str::to_owned,
    );
    let to = to.map_or_else(
        || chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        str::to_owned,
    );
    let from_instant = chrono::DateTime::parse_from_rfc3339(&from)
        .map_err(|_| ApiError::new(400, "INVALID_WINDOW", "from must be an ISO instant"))?;
    let to_instant = chrono::DateTime::parse_from_rfc3339(&to)
        .map_err(|_| ApiError::new(400, "INVALID_WINDOW", "to must be an ISO instant"))?;
    if from_instant > to_instant {
        return Err(ApiError::new(
            400,
            "INVALID_WINDOW",
            "from must be before to",
        ));
    }
    Ok((from, to))
}

fn statement_statuses(gateway_code: &str) -> Vec<String> {
    crate::contracts::provider(gateway_code)
        .map(|contract| {
            contract
                .statement
                .settled_statuses
                .iter()
                .map(|entry| (*entry).to_owned())
                .collect::<Vec<_>>()
        })
        .filter(|entries| !entries.is_empty())
        .unwrap_or_else(|| {
            SETTLED_STATUSES
                .iter()
                .map(|entry| (*entry).to_owned())
                .collect()
        })
}

struct StatementRow {
    id: String,
    updated_at: String,
    line: StatementLine,
}

struct StatementQuery<'a> {
    db: &'a Db,
    gateway_code: &'a str,
    from: &'a str,
    to: &'a str,
    execution_plane: &'a str,
    merchant_scope: Option<&'a str>,
    cursor: Option<&'a (String, String)>,
    limit: Option<i64>,
}

fn query_statement_rows(query: StatementQuery<'_>) -> ApiResult<(Vec<StatementRow>, i64)> {
    let StatementQuery {
        db,
        gateway_code,
        from,
        to,
        execution_plane,
        merchant_scope,
        cursor,
        limit,
    } = query;
    let statuses = statement_statuses(gateway_code);
    let placeholders = std::iter::repeat_n("?", statuses.len())
        .collect::<Vec<_>>()
        .join(",");
    let mut clauses = vec![
        "execution_plane = ?".to_owned(),
        "gateway_code = ?".to_owned(),
        format!("status IN ({placeholders})"),
        "COALESCE(updated_at, created_at) >= ?".to_owned(),
        "COALESCE(updated_at, created_at) <= ?".to_owned(),
    ];
    let mut params = vec![text(execution_plane), text(gateway_code)];
    for status in &statuses {
        params.push(text(status.clone()));
    }
    params.push(text(from));
    params.push(text(to));
    if let Some(scope) = merchant_scope {
        clauses.push("merchant_id = ?".to_owned());
        params.push(text(scope));
    }
    if let Some((settled_at, row_id)) = cursor {
        clauses.push(
            "(COALESCE(updated_at, created_at) > ? OR (COALESCE(updated_at, created_at) = ? AND id > ?))"
                .to_owned(),
        );
        params.push(text(settled_at.clone()));
        params.push(text(settled_at.clone()));
        params.push(text(row_id.clone()));
    }
    let where_clause = clauses.join(" AND ");
    let mut total_clauses = vec![
        "execution_plane = ?".to_owned(),
        "gateway_code = ?".to_owned(),
        format!("status IN ({placeholders})"),
        "COALESCE(updated_at, created_at) >= ?".to_owned(),
        "COALESCE(updated_at, created_at) <= ?".to_owned(),
    ];
    let mut total_params = vec![text(execution_plane), text(gateway_code)];
    for status in &statuses {
        total_params.push(text(status.clone()));
    }
    total_params.push(text(from));
    total_params.push(text(to));
    if let Some(scope) = merchant_scope {
        total_clauses.push("merchant_id = ?".to_owned());
        total_params.push(text(scope));
    }
    let total: i64 = db
        .query_one_json(
            &format!(
                "SELECT COUNT(*) AS count FROM fake_transactions WHERE {}",
                total_clauses.join(" AND ")
            ),
            total_params,
        )?
        .and_then(|row| row.get("count").and_then(Value::as_i64))
        .unwrap_or(0);
    let fetch_limit = limit.map_or(1000, |value| value.clamp(1, 100_000));
    let mut page_params = params;
    page_params.push(crate::db::int(fetch_limit + 1));
    let rows = db.query_json(
        &format!(
            "SELECT id, provider_reference, our_reference, normalized_amount_lyd, gateway_fee_lyd, currency, status, COALESCE(updated_at, created_at) AS settled_at
             FROM fake_transactions WHERE {where_clause}
             ORDER BY COALESCE(updated_at, created_at) ASC, id ASC LIMIT ?"
        ),
        page_params,
    )?;
    let rows = rows
        .into_iter()
        .map(|row| {
            let settled_at = row
                .get("settled_at")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let line = StatementLine {
                provider_reference: row
                    .get("provider_reference")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                our_reference: row
                    .get("our_reference")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                // The statement reports the gross settled amount captured for the attempt;
                // refunds are represented by the line status (REFUNDED / PARTIALLY_REFUNDED)
                // and the clearing ledger rather than replacing the amount with zero.
                amount: row
                    .get("normalized_amount_lyd")
                    .and_then(Value::as_str)
                    .unwrap_or("0.0000")
                    .to_owned(),
                fee: row
                    .get("gateway_fee_lyd")
                    .and_then(Value::as_str)
                    .unwrap_or("0.0000")
                    .to_owned(),
                currency: row
                    .get("currency")
                    .and_then(Value::as_str)
                    .unwrap_or("LYD")
                    .to_owned(),
                status: row
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                settled_at: settled_at.clone(),
            };
            StatementRow {
                id,
                updated_at: settled_at,
                line,
            }
        })
        .collect::<Vec<_>>();
    Ok((rows, total))
}

fn lines_for(
    db: &Db,
    gateway_code: &str,
    from: &str,
    to: &str,
    _statuses: &[&str],
    execution_plane: &str,
) -> ApiResult<Vec<StatementLine>> {
    let (rows, _) = query_statement_rows(StatementQuery {
        db,
        gateway_code,
        from,
        to,
        execution_plane,
        merchant_scope: None,
        cursor: None,
        limit: Some(100_000),
    })?;
    Ok(rows.into_iter().map(|row| row.line).collect())
}

#[derive(Debug, Clone, Default)]
pub struct Anomalies {
    /// Percentage of statement lines that get a synthetic fee variance (probability only, not
    /// money). Bounded to 0..=100 by the portal parser.
    pub fee_variance_percent: f64,
    /// Legacy boundary field: the portal normalises this value to exact 4-decimal half-up
    /// micros before passing it (within `MAX_FEE_VARIANCE_AMOUNT`). Internally it is converted
    /// from its shortest exact decimal form to integer micros; no monetary arithmetic uses f64.
    pub fee_variance_amount: f64,
    pub omit_one: bool,
    pub add_unrecorded: bool,
}

/// Converts the portal-normalised fee-variance value to exact integer micros using its exact
/// decimal representation (never f64 arithmetic). Out-of-range/non-finite values add nothing.
fn fee_variance_micros(value: f64) -> i64 {
    if !value.is_finite() || value <= 0.0 || value > 1_000_000_000.0 {
        return 0;
    }
    let text = format!("{value}");
    crate::money::parse_scaled(&text, 4)
        .and_then(|scaled| i64::try_from(scaled).ok())
        .unwrap_or(0)
}

/// Exact internal representation of statement anomalies: fee variance is integer 4-decimal
/// micros, never a float. The portal boundary normalises its input to 4 decimals and converts
/// through `ExactAnomalies::from_anomalies`.
#[derive(Debug, Clone, Default)]
pub struct ExactAnomalies {
    pub fee_variance_percent: f64,
    pub fee_variance_micros: i64,
    pub omit_one: bool,
    pub add_unrecorded: bool,
}

impl ExactAnomalies {
    #[must_use]
    pub fn from_anomalies(anomalies: &Anomalies) -> Self {
        Self {
            fee_variance_percent: anomalies.fee_variance_percent,
            fee_variance_micros: fee_variance_micros(anomalies.fee_variance_amount),
            omit_one: anomalies.omit_one,
            add_unrecorded: anomalies.add_unrecorded,
        }
    }
}

#[must_use]
pub fn apply_anomalies(
    lines: &[StatementLine],
    anomalies: &Anomalies,
    seed: &str,
) -> Vec<StatementLine> {
    apply_anomalies_exact(lines, &ExactAnomalies::from_anomalies(anomalies), seed)
}

#[must_use]
pub fn apply_anomalies_exact(
    lines: &[StatementLine],
    anomalies: &ExactAnomalies,
    seed: &str,
) -> Vec<StatementLine> {
    let mut output = lines.to_vec();
    if anomalies.fee_variance_percent > 0.0 {
        let variance_micros = anomalies.fee_variance_micros.max(0);
        if variance_micros > 0 {
            let mut prng = Prng::new(seed);
            output = output
                .into_iter()
                .map(|mut line| {
                    if prng.chance(anomalies.fee_variance_percent) {
                        let base_micros = crate::money::parse_scaled(&line.fee, 4)
                            .and_then(|scaled| i64::try_from(scaled).ok())
                            .unwrap_or(0);
                        if let Some(fee) = base_micros.checked_add(variance_micros) {
                            line.fee = crate::money::lyd(fee);
                        }
                    }
                    line
                })
                .collect();
        }
    }
    if anomalies.omit_one && !output.is_empty() {
        output.pop();
    }
    if anomalies.add_unrecorded {
        let stamp = chrono::Utc::now().timestamp_millis();
        output.push(StatementLine {
            provider_reference: format!("FK-UNRECORDED-{stamp}"),
            our_reference: format!("UNRECORDED-{stamp}"),
            amount: "10.0000".to_owned(),
            fee: "0.0000".to_owned(),
            currency: "LYD".to_owned(),
            status: "PAID".to_owned(),
            settled_at: now_iso(),
        });
    }
    output
}

/// Escapes one RFC 4180 CSV field and neutralises spreadsheet formula injection prefixes.
#[must_use]
pub fn csv_field(value: &str) -> String {
    let mut guarded = value.to_owned();
    if let Some(first) = guarded.trim_start().chars().next() {
        if matches!(first, '=' | '+' | '-' | '@' | '\t' | '\r') {
            guarded = format!("'{guarded}");
        }
    }
    if guarded.contains(',')
        || guarded.contains('"')
        || guarded.contains('\n')
        || guarded.contains('\r')
    {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

/// Joins fields as one RFC 4180 CSV row with escaping and formula-injection protection.
#[must_use]
pub fn csv_row(fields: &[&str]) -> String {
    fields
        .iter()
        .map(|field| csv_field(field))
        .collect::<Vec<_>>()
        .join(",")
}

#[must_use]
pub fn to_csv(lines: &[StatementLine]) -> String {
    let header = "provider_reference,our_reference,amount,fee,currency,status,settled_at";
    let body = lines
        .iter()
        .map(|line| {
            csv_row(&[
                line.provider_reference.as_str(),
                line.our_reference.as_str(),
                line.amount.as_str(),
                line.fee.as_str(),
                line.currency.as_str(),
                line.status.as_str(),
                line.settled_at.as_str(),
            ])
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("{header}\n{body}\n")
}

/// One paginated/streamed provider statement page with content negotiation, keyset cursor,
/// truncation metadata and checksum.
#[derive(Debug, Clone)]
pub struct GatewayStatementPage {
    pub content_type: String,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
    pub format: String,
    pub from: String,
    pub to: String,
    pub currency: String,
    pub row_count: usize,
    pub total_count: i64,
    pub truncated: bool,
    pub next_cursor: Option<String>,
    pub checksum: String,
    pub gateway_code: String,
    pub execution_plane: String,
}

pub struct StatementRequestOptions<'a> {
    pub gateway_code: &'a str,
    pub execution_plane: &'a str,
    pub merchant_scope: Option<&'a str>,
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub format: Option<&'a str>,
    pub accept: Option<&'a str>,
    pub cursor: Option<&'a str>,
    pub limit: Option<i64>,
}

fn encode_cursor(settled_at: &str, id: &str) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("{settled_at}|{id}").as_bytes())
}

fn decode_cursor(cursor: &str) -> ApiResult<(String, String)> {
    use base64::Engine as _;
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(cursor.trim().as_bytes())
        .map_err(|_| ApiError::new(400, "INVALID_REQUEST", "Statement cursor is invalid"))?;
    let text = String::from_utf8(decoded)
        .map_err(|_| ApiError::new(400, "INVALID_REQUEST", "Statement cursor is invalid"))?;
    let Some((settled_at, id)) = text.split_once('|') else {
        return Err(ApiError::new(
            400,
            "INVALID_REQUEST",
            "Statement cursor is invalid",
        ));
    };
    if settled_at.is_empty() || id.is_empty() {
        return Err(ApiError::new(
            400,
            "INVALID_REQUEST",
            "Statement cursor is invalid",
        ));
    }
    Ok((settled_at.to_owned(), id.to_owned()))
}

fn resolve_statement_format(
    gateway_code: &str,
    format: Option<&str>,
    accept: Option<&str>,
) -> ApiResult<String> {
    let allowed: Vec<String> = crate::contracts::provider(gateway_code)
        .map(|contract| {
            contract
                .statement
                .formats
                .iter()
                .map(|entry| (*entry).to_owned())
                .collect()
        })
        .filter(|entries: &Vec<String>| !entries.is_empty())
        .unwrap_or_else(|| vec!["csv".to_owned(), "json".to_owned(), "xlsx".to_owned()]);
    let chosen = match format.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.to_ascii_lowercase(),
        None => {
            let accept = accept.unwrap_or_default().to_ascii_lowercase();
            if accept.contains("application/json") || accept.contains("+json") {
                "json".to_owned()
            } else if accept.contains("spreadsheetml")
                || accept.contains("application/vnd.ms-excel")
            {
                "xlsx".to_owned()
            } else {
                "csv".to_owned()
            }
        }
    };
    if !allowed.iter().any(|entry| entry == &chosen) {
        return Err(ApiError::new(
            400,
            "INVALID_REQUEST",
            format!("format must be one of {}", allowed.join(", ")),
        ));
    }
    Ok(chosen)
}

pub fn gateway_statement_page_in_plane(
    db: &Db,
    options: &StatementRequestOptions<'_>,
) -> ApiResult<GatewayStatementPage> {
    let (from, to) = normalize_window(options.from, options.to)?;
    let format = resolve_statement_format(options.gateway_code, options.format, options.accept)?;
    let cursor = options
        .cursor
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(decode_cursor)
        .transpose()?;
    if let Some(limit) = options.limit {
        if !(1..=100_000).contains(&limit) {
            return Err(ApiError::new(
                400,
                "INVALID_REQUEST",
                "limit must be between 1 and 100000",
            ));
        }
    }
    let default_page = crate::contracts::provider(options.gateway_code)
        .map(|contract| contract.statement.page_size)
        .filter(|value| *value > 0)
        .unwrap_or(1000);
    let effective_limit = options.limit.unwrap_or(default_page);
    let (mut rows, total_count) = query_statement_rows(StatementQuery {
        db,
        gateway_code: options.gateway_code,
        from: &from,
        to: &to,
        execution_plane: options.execution_plane,
        merchant_scope: options.merchant_scope,
        cursor: cursor.as_ref(),
        limit: Some(effective_limit),
    })?;
    let truncated = rows.len() as i64 > effective_limit;
    if truncated {
        rows.truncate(effective_limit as usize);
    }
    let next_cursor = if truncated {
        rows.last()
            .map(|row| encode_cursor(&row.updated_at, &row.id))
    } else {
        None
    };
    let lines: Vec<StatementLine> = rows.into_iter().map(|row| row.line).collect();
    let currency = {
        let first = lines
            .first()
            .map(|line| line.currency.clone())
            .unwrap_or_else(|| "LYD".to_owned());
        if lines.iter().any(|line| line.currency != first) {
            "MIXED".to_owned()
        } else {
            first
        }
    };
    let row_count = lines.len();
    let (content_type, body, checksum) = match format.as_str() {
        "json" => {
            let lines_json = Value::Array(lines.iter().map(StatementLine::to_json).collect());
            let canonical_lines = lines_json.to_string();
            let checksum = crate::crypto::sha256_hex(canonical_lines.as_bytes());
            let body = json!({
                "gateway": options.gateway_code,
                "gateway_code": options.gateway_code,
                "window_start": from,
                "window_end": to,
                "from": from,
                "to": to,
                "currency": currency,
                "execution_plane": options.execution_plane,
                "row_count": row_count,
                "rows": row_count,
                "total_count": total_count,
                "truncated": truncated,
                "next_cursor": next_cursor,
                "page_size": effective_limit,
                "format": "json",
                "checksum": checksum,
                "checksum_sha256": checksum,
                "lines": lines_json,
            });
            (
                "application/json; charset=utf-8".to_owned(),
                body.to_string().into_bytes(),
                checksum,
            )
        }
        "xlsx" => {
            let body = statement_xlsx(options.gateway_code, &lines);
            let checksum = crate::crypto::sha256_hex(&body);
            (
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_owned(),
                body,
                checksum,
            )
        }
        _ => {
            let body = to_csv(&lines);
            let checksum = crate::crypto::sha256_hex(body.as_bytes());
            ("text/csv".to_owned(), body.into_bytes(), checksum)
        }
    };
    let mut headers = vec![
        ("x-statement-sha256".to_owned(), checksum.clone()),
        ("x-statement-row-count".to_owned(), row_count.to_string()),
        (
            "x-statement-total-count".to_owned(),
            total_count.to_string(),
        ),
        ("x-statement-truncated".to_owned(), truncated.to_string()),
        ("x-statement-format".to_owned(), format.clone()),
    ];
    if let Some(cursor) = &next_cursor {
        headers.push(("x-statement-next-cursor".to_owned(), cursor.clone()));
    }
    Ok(GatewayStatementPage {
        content_type,
        body,
        headers,
        format,
        from,
        to,
        currency,
        row_count,
        total_count,
        truncated,
        next_cursor,
        checksum,
        gateway_code: options.gateway_code.to_owned(),
        execution_plane: options.execution_plane.to_owned(),
    })
}

/// Gateway-side `/statement` endpoint body in CSV, JSON or XLSX for one plane.
pub fn gateway_statement_in_plane(
    db: &Db,
    gateway_code: &str,
    from: Option<&str>,
    to: Option<&str>,
    format: &str,
    execution_plane: &str,
) -> ApiResult<(String, String)> {
    let page = gateway_statement_page_in_plane(
        db,
        &StatementRequestOptions {
            gateway_code,
            execution_plane,
            merchant_scope: None,
            from,
            to,
            format: Some(format),
            accept: None,
            cursor: None,
            limit: None,
        },
    )?;
    Ok((
        page.content_type,
        String::from_utf8_lossy(&page.body).into_owned(),
    ))
}

pub fn gateway_statement(
    db: &Db,
    gateway_code: &str,
    from: Option<&str>,
    to: Option<&str>,
    format: &str,
) -> ApiResult<(String, String)> {
    let plane = db.plane().to_owned();
    gateway_statement_in_plane(db, gateway_code, from, to, format, &plane)
}

#[derive(Debug)]
pub struct GeneratedStatement {
    pub id: String,
    pub gateway_code: String,
    pub execution_plane: String,
    pub currency: String,
    pub from: String,
    pub to: String,
    pub lines: Vec<StatementLine>,
    pub format: String,
}

pub fn generate_statement_in_plane(
    db: &Db,
    gateway_code: &str,
    from: Option<&str>,
    to: Option<&str>,
    format: &str,
    anomalies: &Anomalies,
    execution_plane: &str,
) -> ApiResult<GeneratedStatement> {
    let (from, to) = normalize_window(from, to)?;
    let base = lines_for(
        db,
        gateway_code,
        &from,
        &to,
        &SETTLED_STATUSES,
        execution_plane,
    )?;
    let lines = apply_anomalies(&base, anomalies, &format!("{gateway_code}:{from}:{to}"));
    let statement_currency = {
        let first = lines
            .first()
            .map(|line| line.currency.clone())
            .unwrap_or_else(|| "LYD".to_owned());
        if lines.iter().any(|line| line.currency != first) {
            "MIXED".to_owned()
        } else {
            first
        }
    };
    let id = uuid_v7();
    db.execute(
        "INSERT INTO fake_statements (id, gateway_code, execution_plane, currency, format, window_start, window_end, anomaly_json, row_count, created_at)
         VALUES (?,?,?,?,?,?,?,?,?,?)",
        vec![
            text(id.clone()),
            text(gateway_code),
            text(execution_plane),
            text(statement_currency.clone()),
            text(format),
            text(from.clone()),
            text(to.clone()),
            text(
                json!({
                    "feeVariancePercent": anomalies.fee_variance_percent,
                    "feeVarianceAmount": anomalies.fee_variance_amount,
                    "omitOne": anomalies.omit_one,
                    "addUnrecorded": anomalies.add_unrecorded,
                })
                .to_string(),
            ),
            crate::db::int(lines.len() as i64),
            text(now_iso()),
        ],
    )?;
    Ok(GeneratedStatement {
        id,
        gateway_code: gateway_code.to_owned(),
        execution_plane: execution_plane.to_owned(),
        currency: statement_currency,
        from,
        to,
        lines,
        format: format.to_owned(),
    })
}

pub fn generate_statement(
    db: &Db,
    gateway_code: &str,
    from: Option<&str>,
    to: Option<&str>,
    format: &str,
    anomalies: &Anomalies,
) -> ApiResult<GeneratedStatement> {
    let plane = db.plane().to_owned();
    generate_statement_in_plane(db, gateway_code, from, to, format, anomalies, &plane)
}

// ---------------------------------------------------------------------------------------------
// XLSX (store-only ZIP + OOXML)
// ---------------------------------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

struct ZipEntry {
    name: String,
    data: Vec<u8>,
}

fn local_header(entry: &ZipEntry) -> Vec<u8> {
    let name = entry.name.as_bytes();
    let mut header = Vec::with_capacity(30 + name.len() + entry.data.len());
    push_u32(&mut header, 0x0403_4b50);
    push_u16(&mut header, 20);
    push_u16(&mut header, 0);
    push_u16(&mut header, 0);
    push_u16(&mut header, 0);
    push_u16(&mut header, 0);
    push_u32(&mut header, crc32(&entry.data));
    push_u32(&mut header, entry.data.len() as u32);
    push_u32(&mut header, entry.data.len() as u32);
    push_u16(&mut header, name.len() as u16);
    push_u16(&mut header, 0);
    header.extend_from_slice(name);
    header.extend_from_slice(&entry.data);
    header
}

fn central_header(entry: &ZipEntry, offset: u32) -> Vec<u8> {
    let name = entry.name.as_bytes();
    let mut header = Vec::with_capacity(46 + name.len());
    push_u32(&mut header, 0x0201_4b50);
    push_u16(&mut header, 20);
    push_u16(&mut header, 20);
    push_u16(&mut header, 0);
    push_u16(&mut header, 0);
    push_u16(&mut header, 0);
    push_u16(&mut header, 0);
    push_u32(&mut header, crc32(&entry.data));
    push_u32(&mut header, entry.data.len() as u32);
    push_u32(&mut header, entry.data.len() as u32);
    push_u16(&mut header, name.len() as u16);
    push_u16(&mut header, 0);
    push_u16(&mut header, 0);
    push_u16(&mut header, 0);
    push_u16(&mut header, 0);
    push_u32(&mut header, 0);
    push_u32(&mut header, offset);
    header.extend_from_slice(name);
    header
}

fn zip(entries: &[ZipEntry]) -> Vec<u8> {
    let mut locals = Vec::new();
    let mut centrals = Vec::new();
    let mut offset = 0u32;
    for entry in entries {
        let local = local_header(entry);
        centrals.push(central_header(entry, offset));
        offset = offset.saturating_add(local.len() as u32);
        locals.extend_from_slice(&local);
    }
    let central_directory: Vec<u8> = centrals.concat();
    let mut eocd = Vec::with_capacity(22);
    push_u32(&mut eocd, 0x0605_4b50);
    push_u16(&mut eocd, 0);
    push_u16(&mut eocd, 0);
    push_u16(&mut eocd, entries.len() as u16);
    push_u16(&mut eocd, entries.len() as u16);
    push_u32(&mut eocd, central_directory.len() as u32);
    push_u32(&mut eocd, offset);
    push_u16(&mut eocd, 0);
    let mut output = locals;
    output.extend_from_slice(&central_directory);
    output.extend_from_slice(&eocd);
    output
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn column_name(index: usize) -> String {
    let mut name = String::new();
    let mut current = index + 1;
    while current > 0 {
        let remainder = (current - 1) % 26;
        name.insert(0, char::from(b'A' + remainder as u8));
        current = (current - 1) / 26;
    }
    name
}

/// A spreadsheet cell. Numbers are written as real numeric cells carrying an exact decimal
/// value (`<v>` text); everything else is an inline string. Money never passes through f64.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Text(String),
    Number(Decimal),
}

impl From<String> for Cell {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for Cell {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

/// Exact decimal text for a numeric cell. Trailing fractional zeros are normalized (`10.5000`
/// -> `10.5`) without any binary floating-point conversion; zero (including negative zero) is `0`.
fn number_text(value: &Decimal) -> String {
    let normalized = value.normalize();
    if normalized.is_zero() {
        "0".to_owned()
    } else {
        normalized.to_string()
    }
}

fn cell_xml(reference: &str, cell: &Cell) -> String {
    match cell {
        Cell::Number(value) => {
            format!("<c r=\"{reference}\"><v>{}</v></c>", number_text(value))
        }
        Cell::Text(text) => format!(
            "<c r=\"{reference}\" t=\"inlineStr\"><is><t>{}</t></is></c>",
            escape_xml(text)
        ),
    }
}

fn sheet_xml(rows: &[Vec<Cell>]) -> String {
    let body = rows
        .iter()
        .enumerate()
        .map(|(row_index, row)| {
            let cells = row
                .iter()
                .enumerate()
                .map(|(column_index, value)| {
                    let reference = format!("{}{}", column_name(column_index), row_index + 1);
                    cell_xml(&reference, value)
                })
                .collect::<Vec<_>>()
                .join("");
            format!("<row r=\"{}\">{cells}</row>", row_index + 1)
        })
        .collect::<Vec<_>>()
        .join("");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>{body}</sheetData></worksheet>"
    )
}

/// Builds a sheet of text-only cells (the original API).
#[must_use]
pub fn build_xlsx(sheet_name: &str, rows: &[Vec<String>]) -> Vec<u8> {
    let cells: Vec<Vec<Cell>> = rows
        .iter()
        .map(|row| row.iter().cloned().map(Cell::Text).collect())
        .collect();
    build_xlsx_cells(sheet_name, &cells)
}

/// Builds a sheet with typed cells; numbers become `<v>` numeric cells.
#[must_use]
pub fn build_xlsx_cells(sheet_name: &str, rows: &[Vec<Cell>]) -> Vec<u8> {
    let entries = vec![
        ZipEntry {
            name: "[Content_Types].xml".to_owned(),
            data: b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n<Default Extension=\"xml\" ContentType=\"application/xml\"/>\n<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\n<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\n</Types>".to_vec(),
        },
        ZipEntry {
            name: "_rels/.rels".to_owned(),
            data: b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\n</Relationships>".to_vec(),
        },
        ZipEntry {
            name: "xl/workbook.xml".to_owned(),
            data: format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\n<sheets><sheet name=\"{}\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
                escape_xml(&sheet_name.chars().take(31).collect::<String>())
            )
            .into_bytes(),
        },
        ZipEntry {
            name: "xl/_rels/workbook.xml.rels".to_owned(),
            data: b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\n</Relationships>".to_vec(),
        },
        ZipEntry {
            name: "xl/worksheets/sheet1.xml".to_owned(),
            data: sheet_xml(rows).into_bytes(),
        },
    ];
    zip(&entries)
}

/// Parses a money string into an exact spreadsheet decimal cell. A non-numeric or out-of-range
/// value stays text instead of emitting an approximate float value.
fn money_cell(value: &str) -> Cell {
    match value.trim().parse::<Decimal>() {
        Ok(number) => Cell::Number(number),
        Err(_) => Cell::Text(value.to_owned()),
    }
}

#[must_use]
pub fn statement_xlsx(gateway_code: &str, lines: &[StatementLine]) -> Vec<u8> {
    let mut rows: Vec<Vec<Cell>> = vec![vec![
        Cell::Text("provider_reference".to_owned()),
        Cell::Text("our_reference".to_owned()),
        Cell::Text("amount".to_owned()),
        Cell::Text("fee".to_owned()),
        Cell::Text("currency".to_owned()),
        Cell::Text("status".to_owned()),
        Cell::Text("settled_at".to_owned()),
    ]];
    rows.extend(lines.iter().map(|line| {
        vec![
            Cell::Text(line.provider_reference.clone()),
            Cell::Text(line.our_reference.clone()),
            money_cell(&line.amount),
            money_cell(&line.fee),
            Cell::Text(line.currency.clone()),
            Cell::Text(line.status.clone()),
            Cell::Text(line.settled_at.clone()),
        ]
    }));
    build_xlsx_cells(&format!("{gateway_code} settlement"), &rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{insert_transaction, Transaction};

    fn transaction(db: &Db, reference: &str, status: &str) -> Transaction {
        let now = now_iso();
        let row = Transaction {
            id: uuid_v7(),
            gateway_code: "edfali".to_owned(),
            rail_code: "edfali".to_owned(),
            execution_plane: "SANDBOX".to_owned(),
            env: "SANDBOX".to_owned(),
            our_reference: reference.to_owned(),
            provider_reference: format!("FK-{reference}"),
            network_reference: None,
            idempotency_key: None,
            requested_amount_wire: "10.00".to_owned(),
            normalized_amount_lyd: "10.0000".to_owned(),
            settled_amount_lyd: Some("10.0000".to_owned()),
            gateway_fee_lyd: "0.1000".to_owned(),
            currency: "LYD".to_owned(),
            collection_mode: "OTP_PULL".to_owned(),
            customer_identifier_masked: None,
            expected_otp: None,
            merchant_id: None,
            qr_payload: None,
            deep_link_url: None,
            redirect_url: None,
            account_id: None,
            held_amount_lyd: None,
            status: status.to_owned(),
            assigned_fail_phase: None,
            assigned_failure_mode: None,
            inquiry_override_status: None,
            return_url: None,
            cancel_url: None,
            webhook_url: None,
            is_seeded_historical: 0,
            created_at: now.clone(),
            updated_at: now,
        };
        insert_transaction(db, &row).expect("insert");
        row
    }

    #[test]
    fn csv_escapes_commas_quotes_newlines_and_formula_prefixes() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("line1\nline2"), "\"line1\nline2\"");
        assert_eq!(csv_field("=CMD|' /C calc'!A0"), "'=CMD|' /C calc'!A0");
        assert_eq!(csv_field("+SUM(A1:A2)"), "'+SUM(A1:A2)");
        assert_eq!(csv_field("@SUM(1,2)"), "\"'@SUM(1,2)\"");
        assert_eq!(csv_field("@SUM"), "'@SUM");
        let lines = vec![
            StatementLine {
                provider_reference: "P,1".to_owned(),
                our_reference: "R\"2\"".to_owned(),
                amount: "10.0000".to_owned(),
                fee: "0.1000".to_owned(),
                currency: "LYD".to_owned(),
                status: "PAID".to_owned(),
                settled_at: "2026-01-01T00:00:00.000Z".to_owned(),
            },
            StatementLine {
                provider_reference: "=HYPERLINK(\"http://evil\")".to_owned(),
                our_reference: "line\nbreak".to_owned(),
                amount: "5.0000".to_owned(),
                fee: "0.0000".to_owned(),
                currency: "LYD".to_owned(),
                status: "REFUNDED".to_owned(),
                settled_at: "2026-01-02T00:00:00.000Z".to_owned(),
            },
        ];
        let csv = to_csv(&lines);
        assert!(csv.starts_with(
            "provider_reference,our_reference,amount,fee,currency,status,settled_at\n\"P,1\",\"R\"\"2\"\"\",10.0000,0.1000,LYD,PAID,2026-01-01T00:00:00.000Z\n"
        ), "{csv}");
        assert!(
            csv.contains(
                "\"'=HYPERLINK(\"\"http://evil\"\")\",\"line\nbreak\",5.0000,0.0000,LYD,REFUNDED"
            ),
            "{csv}"
        );
    }

    #[test]
    fn statement_includes_more_than_1000_rows_without_silent_truncation() {
        let db = Db::memory().expect("db");
        db.transaction(|connection| {
            for index in 0..1005 {
                let row = Transaction {
                    id: uuid_v7(),
                    gateway_code: "edfali".to_owned(),
                    rail_code: "edfali".to_owned(),
                    execution_plane: "SANDBOX".to_owned(),
                    env: "SANDBOX".to_owned(),
                    our_reference: format!("BULK-{index}"),
                    provider_reference: format!("FK-BULK-{index}"),
                    network_reference: None,
                    idempotency_key: None,
                    requested_amount_wire: "10.00".to_owned(),
                    normalized_amount_lyd: "10.0000".to_owned(),
                    settled_amount_lyd: Some("10.0000".to_owned()),
                    gateway_fee_lyd: "0.1000".to_owned(),
                    currency: "LYD".to_owned(),
                    collection_mode: "OTP_PULL".to_owned(),
                    customer_identifier_masked: None,
                    expected_otp: None,
                    merchant_id: None,
                    qr_payload: None,
                    deep_link_url: None,
                    redirect_url: None,
                    account_id: None,
                    held_amount_lyd: None,
                    status: "PAID".to_owned(),
                    assigned_fail_phase: None,
                    assigned_failure_mode: None,
                    inquiry_override_status: None,
                    return_url: None,
                    cancel_url: None,
                    webhook_url: None,
                    is_seeded_historical: 0,
                    created_at: "2026-02-01T00:00:00.000Z".to_owned(),
                    updated_at: "2026-02-01T00:00:00.000Z".to_owned(),
                };
                crate::db::insert_transaction_conn(connection, &row)?;
            }
            Ok(())
        })
        .expect("insert bulk");
        let generated = generate_statement_in_plane(
            &db,
            "edfali",
            Some("2026-01-01T00:00:00.000Z"),
            Some("2026-03-01T00:00:00.000Z"),
            "csv",
            &Anomalies::default(),
            "SANDBOX",
        )
        .expect("statement");
        assert_eq!(generated.lines.len(), 1005);
        let csv = to_csv(&generated.lines);
        assert_eq!(csv.lines().count(), 1006);
        assert!(csv.contains("BULK-1004"));
    }

    #[test]
    fn csv_has_the_header_and_one_line_per_settlement() {
        let db = Db::memory().expect("db");
        transaction(&db, "STMT-1", "PAID");
        transaction(&db, "STMT-2", "AWAITING_ACTION");
        let (content_type, body) =
            gateway_statement(&db, "edfali", None, None, "csv").expect("stmt");
        assert_eq!(content_type, "text/csv");
        assert!(body.starts_with(
            "provider_reference,our_reference,amount,fee,currency,status,settled_at\nFK-STMT-1,STMT-1,10.0000,0.1000,LYD,PAID,"
        ));
        assert_eq!(body.lines().count(), 2);
    }

    #[test]
    fn anomalies_inject_variance_omission_and_unrecorded_lines() {
        let base = vec![StatementLine {
            provider_reference: "P".to_owned(),
            our_reference: "O".to_owned(),
            amount: "10.0000".to_owned(),
            fee: "0.0000".to_owned(),
            currency: "LYD".to_owned(),
            status: "PAID".to_owned(),
            settled_at: "2026-01-01T00:00:00.000Z".to_owned(),
        }];
        let with_all = apply_anomalies(
            &base,
            &Anomalies {
                fee_variance_percent: 100.0,
                fee_variance_amount: 0.15,
                omit_one: false,
                add_unrecorded: true,
            },
            "seed",
        );
        assert_eq!(with_all.len(), 2);
        assert_eq!(with_all[0].fee, "0.1500");
        assert!(with_all[1].our_reference.starts_with("UNRECORDED-"));
        let omitted = apply_anomalies(
            &base,
            &Anomalies {
                omit_one: true,
                ..Anomalies::default()
            },
            "seed",
        );
        assert!(omitted.is_empty());
    }

    #[test]
    fn xlsx_is_a_zip_with_the_ooxml_parts() {
        let bytes = build_xlsx("Test sheet", &[vec!["a".to_owned(), "b".to_owned()]]);
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("xl/workbook.xml"));
        assert!(text.contains("xl/worksheets/sheet1.xml"));
        assert!(text.contains("sheetData"));
    }

    #[test]
    fn statement_amount_and_fee_are_numeric_cells() {
        let lines = vec![StatementLine {
            provider_reference: "FK-1".to_owned(),
            our_reference: "R-1".to_owned(),
            amount: "10.5000".to_owned(),
            fee: "0.1000".to_owned(),
            currency: "LYD".to_owned(),
            status: "PAID".to_owned(),
            settled_at: "2026-01-01T00:00:00.000Z".to_owned(),
        }];
        let bytes = statement_xlsx("edfali", &lines);
        let text = String::from_utf8_lossy(&bytes);
        // C2 = amount, D2 = fee; no `t="inlineStr"` on either.
        assert!(text.contains("<c r=\"C2\"><v>10.5</v></c>"), "{text}");
        assert!(text.contains("<c r=\"D2\"><v>0.1</v></c>"), "{text}");
        // The references stay strings.
        assert!(text.contains("<c r=\"A2\" t=\"inlineStr\"><is><t>FK-1</t></is></c>"));
        // A non-numeric amount falls back to text instead of an invalid `<v>`.
        let mut broken = lines.clone();
        broken[0].amount = "not-a-number".to_owned();
        let text = String::from_utf8_lossy(&statement_xlsx("edfali", &broken)).into_owned();
        assert!(text.contains("t=\"inlineStr\"><is><t>not-a-number</t></is></c>"));
    }

    #[test]
    fn fee_variance_addition_and_xlsx_cells_are_exact_decimals() {
        let base = vec![StatementLine {
            provider_reference: "P".to_owned(),
            our_reference: "O".to_owned(),
            amount: "999999999.9999".to_owned(),
            fee: "0.1000".to_owned(),
            currency: "LYD".to_owned(),
            status: "PAID".to_owned(),
            settled_at: "2026-01-01T00:00:00.000Z".to_owned(),
        }];
        let with_variance = apply_anomalies(
            &base,
            &Anomalies {
                fee_variance_percent: 100.0,
                fee_variance_amount: 0.2,
                omit_one: false,
                add_unrecorded: false,
            },
            "seed",
        );
        assert_eq!(with_variance[0].fee, "0.3000");
        let bytes = statement_xlsx("edfali", &base);
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains("<c r=\"C2\"><v>999999999.9999</v></c>"),
            "{text}"
        );
        assert!(text.contains("<c r=\"D2\"><v>0.1</v></c>"), "{text}");
        // Unparseable / out-of-range money stays text rather than becoming a lossy float.
        let mut overflow = base.clone();
        overflow[0].amount = "9999999999999999999999999999999999999999.0000".to_owned();
        let bytes = statement_xlsx("edfali", &overflow);
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains(
                "t=\"inlineStr\"><is><t>9999999999999999999999999999999999999999.0000</t></is></c>"
            ),
            "{text}"
        );
        // A non-finite f64 anomaly cannot inject a bogus amount.
        let invalid = apply_anomalies(
            &base,
            &Anomalies {
                fee_variance_percent: 100.0,
                fee_variance_amount: f64::NAN,
                omit_one: false,
                add_unrecorded: false,
            },
            "seed",
        );
        assert_eq!(invalid[0].fee, "0.1000");
    }

    #[test]
    fn invalid_window_is_refused() {
        let db = Db::memory().expect("db");
        let error = generate_statement(
            &db,
            "edfali",
            Some("2026-06-01T00:00:00.000Z"),
            Some("2026-01-01T00:00:00.000Z"),
            "json",
            &Anomalies::default(),
        )
        .expect_err("window");
        assert_eq!(error.code, "INVALID_WINDOW");
    }

    #[test]
    fn generated_statement_is_listed() {
        let db = Db::memory().expect("db");
        transaction(&db, "STMT-3", "PAID");
        let generated =
            generate_statement(&db, "edfali", None, None, "json", &Anomalies::default())
                .expect("statement");
        assert_eq!(generated.lines.len(), 1);
        let rows = db
            .query_json("SELECT * FROM fake_statements", vec![])
            .expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["gateway_code"], "edfali");
    }
}
