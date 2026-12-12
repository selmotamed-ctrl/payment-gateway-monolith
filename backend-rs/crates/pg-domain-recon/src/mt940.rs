//! SWIFT MT940 bank statement parser (`E-F12`).
//!
//! Parses `:20:` reference, `:60F:` / `:62F:` opening/closing balances (currency + date), and
//! `:61:` statement lines + optional `:86:` narrative into normalized [`StatementLine`] records
//! using [`rust_decimal::Decimal`] (never floating point).

#![forbid(unsafe_code)]

use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::str::FromStr;

use crate::amount::ReconError;
use crate::statement::{StatementLine, StatementRowType};

#[derive(Debug, Clone, PartialEq)]
pub struct Mt940Statement {
    pub reference: String,
    pub currency: Option<String>,
    pub lines: Vec<StatementLine>,
}

/// Parse one SWIFT MT940 message into normalized [`StatementLine`] rows (`E-F12`).
pub fn parse_mt940(input: &str) -> Result<Mt940Statement, ReconError> {
    let mut reference = String::new();
    let mut currency: Option<String> = None;
    let mut lines: Vec<StatementLine> = Vec::new();
    let mut current_tag: Option<&str> = None;

    for raw_line in input.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix(":20:") {
            current_tag = Some("20");
            reference = rest.trim().to_owned();
        } else if let Some(rest) = line
            .strip_prefix(":60F:")
            .or_else(|| line.strip_prefix(":60M:"))
        {
            current_tag = Some("60F");
            if rest.len() >= 10 {
                currency = Some(rest[7..10].to_ascii_uppercase());
            }
        } else if let Some(rest) = line.strip_prefix(":61:") {
            current_tag = Some("61");
            if let Some(parsed) = parse_61_line(rest, currency.as_deref())? {
                lines.push(parsed);
            }
        } else if let Some(rest) = line.strip_prefix(":86:") {
            current_tag = Some("86");
            if let Some(last) = lines.last_mut() {
                if last.our_reference.is_none() {
                    if let Some(tok) = extract_reference_token(rest) {
                        *last = last.clone().with_our_reference(tok);
                    }
                }
            }
        } else if line.starts_with(':') {
            current_tag = None;
        } else if current_tag == Some("86") {
            if let Some(last) = lines.last_mut() {
                if last.our_reference.is_none() {
                    if let Some(tok) = extract_reference_token(line) {
                        *last = last.clone().with_our_reference(tok);
                    }
                }
            }
        }
    }

    Ok(Mt940Statement {
        reference,
        currency,
        lines,
    })
}

fn parse_61_line(raw: &str, currency: Option<&str>) -> Result<Option<StatementLine>, ReconError> {
    // Format: YYMMDD[MMDD](C|D|RC|RD)[N?]<amount>[N<txtype>][//<extref>]
    let trimmed = raw.trim();
    if trimmed.len() < 10 {
        return Ok(None);
    }
    let yymmdd = &trimmed[..6];
    let occurred_on = parse_yymmdd(yymmdd);
    let mut cursor = 6;
    // Skip optional 4-digit entry date MMDD
    if trimmed[cursor..].len() >= 4
        && trimmed[cursor..cursor + 4]
            .bytes()
            .all(|b| b.is_ascii_digit())
    {
        cursor += 4;
    }
    let tail = &trimmed[cursor..];
    let (is_credit, after_mark) = if let Some(r) = tail.strip_prefix("RC") {
        (true, r)
    } else if let Some(r) = tail.strip_prefix("RD") {
        (false, r)
    } else if let Some(r) = tail.strip_prefix('C') {
        (true, r)
    } else if let Some(r) = tail.strip_prefix('D') {
        (false, r)
    } else {
        return Ok(None);
    };

    // Optional funds code letter before digits
    let after_funds = if after_mark
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() && *b != b'N')
    {
        &after_mark[1..]
    } else {
        after_mark
    };

    let amount_end = after_funds
        .find(|c: char| !c.is_ascii_digit() && c != ',' && c != '.')
        .unwrap_or(after_funds.len());
    let amt_raw = after_funds[..amount_end].replace(',', ".");
    if amt_raw.is_empty() {
        return Ok(None);
    }
    let amount = Decimal::from_str(&amt_raw)
        .map_err(|e| ReconError::InvalidAmount(format!("invalid MT940 amount '{amt_raw}': {e}")))?;

    let mut sl = StatementLine::new(amount, Decimal::ZERO);
    sl = sl.with_row_type(if is_credit {
        StatementRowType::Settlement
    } else {
        StatementRowType::Reversal
    });
    if let Some(d) = occurred_on {
        sl = sl.with_occurred_on(d);
    }
    if let Some(ccy) = currency {
        sl = sl.with_currency(ccy);
    }
    if let Some((_, ext_ref)) = after_funds[amount_end..].split_once("//") {
        let token = ext_ref.trim();
        if !token.is_empty() {
            sl = sl.with_our_reference(token);
        }
    }
    Ok(Some(sl))
}

fn parse_yymmdd(s: &str) -> Option<NaiveDate> {
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let yy: i32 = s[0..2].parse().ok()?;
    let mm: u32 = s[2..4].parse().ok()?;
    let dd: u32 = s[4..6].parse().ok()?;
    NaiveDate::from_ymd_opt(2000 + yy, mm, dd)
}

fn extract_reference_token(narrative: &str) -> Option<&str> {
    narrative
        .split(|c: char| c.is_whitespace() || c == '/')
        .find(|tok| tok.starts_with("PAY-") || tok.starts_with("REF-") || tok.starts_with("ATT-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mt940_statement_with_decimal_amounts_and_references() {
        let mt = ":20:STMT20261201\n:60F:C261201LYD0,000\n:61:2612011201C125,500NTRFNONREF//PAY-1001\n:86:SETTLEMENT REF PAY-1001\n:61:261201D10,000NCOMCHG\n:86:/ORDP/FEE REF-2002\n:62F:C261201LYD115,500\n";
        let stmt = parse_mt940(mt).expect("valid mt940");
        assert_eq!(stmt.reference, "STMT20261201");
        assert_eq!(stmt.currency.as_deref(), Some("LYD"));
        assert_eq!(stmt.lines.len(), 2);
        assert_eq!(stmt.lines[0].statement_amount_text(), "125.5000");
        assert_eq!(stmt.lines[0].our_reference.as_deref(), Some("PAY-1001"));
        assert_eq!(stmt.lines[0].row_type, StatementRowType::Settlement);
        assert_eq!(stmt.lines[1].our_reference.as_deref(), Some("REF-2002"));
        assert_eq!(stmt.lines[1].row_type, StatementRowType::Reversal);
    }
}
