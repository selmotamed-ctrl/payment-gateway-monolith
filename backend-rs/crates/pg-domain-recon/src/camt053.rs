//! ISO 20022 `camt.053` XML statement parser (`E-F12`).
//!
//! Extracts `<Ntry>` statement entries, `<Amt Ccy="...">`, `<CdtDbtInd>` (`CRDT`/`DBIT`),
//! `<BookgDt><Dt>`, and `<NtryRef>` / `<EndToEndId>` into normalized [`StatementLine`] rows.

#![forbid(unsafe_code)]

use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::amount::ReconError;
use crate::statement::{StatementLine, StatementRowType};

/// Parse an ISO 20022 `camt.053` XML document into normalized [`StatementLine`] entries (`E-F12`).
pub fn parse_camt053(xml: &str) -> Result<Vec<StatementLine>, ReconError> {
    let mut lines = Vec::new();
    let mut remaining = xml;
    while let Some(start) = remaining.find("<Ntry>") {
        let after_start = &remaining[start + "<Ntry>".len()..];
        let Some(end) = after_start.find("</Ntry>") else {
            break;
        };
        let entry_xml = &after_start[..end];
        remaining = &after_start[end + "</Ntry>".len()..];

        let (ccy, amount_str) = extract_amt(entry_xml)
            .ok_or_else(|| ReconError::InvalidAmount("camt.053 <Ntry> missing <Amt>".to_owned()))?;
        let amount = Decimal::from_str(amount_str.trim()).map_err(|e| {
            ReconError::InvalidAmount(format!("invalid camt.053 amount '{amount_str}': {e}"))
        })?;
        let cdt_dbt = extract_tag_text(entry_xml, "CdtDbtInd").unwrap_or("CRDT");
        let row_type = if cdt_dbt.eq_ignore_ascii_case("DBIT") {
            StatementRowType::Reversal
        } else {
            StatementRowType::Settlement
        };
        let mut sl = StatementLine::new(amount, Decimal::ZERO).with_row_type(row_type);
        if let Some(c) = ccy {
            sl = sl.with_currency(c);
        }
        if let Some(dt_raw) = extract_tag_text(entry_xml, "Dt") {
            if let Ok(d) = NaiveDate::parse_from_str(dt_raw.trim(), "%Y-%m-%d") {
                sl = sl.with_occurred_on(d);
            }
        }
        if let Some(r) = extract_tag_text(entry_xml, "EndToEndId")
            .or_else(|| extract_tag_text(entry_xml, "NtryRef"))
        {
            let trimmed = r.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("NOTPROVIDED") {
                sl = sl.with_our_reference(trimmed);
            }
        }
        lines.push(sl);
    }
    Ok(lines)
}

fn extract_tag_text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)?;
    Some(&xml[start..start + end])
}

fn extract_amt(xml: &str) -> Option<(Option<&str>, &str)> {
    let start = xml.find("<Amt")?;
    let rest = &xml[start..];
    let gt = rest.find('>')?;
    let attrs = &rest[..gt];
    let body_start = gt + 1;
    let close = rest[body_start..].find("</Amt>")?;
    let amount = &rest[body_start..body_start + close];
    let ccy = attrs
        .split("Ccy=\"")
        .nth(1)
        .and_then(|s| s.split('"').next());
    Some((ccy, amount))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_camt053_entries_precisely() {
        let xml = r#"
        <Document>
          <BkToCstmrStmt>
            <Stmt>
              <Ntry>
                <NtryRef>PAY-9001</NtryRef>
                <Amt Ccy="LYD">250.750</Amt>
                <CdtDbtInd>CRDT</CdtDbtInd>
                <BookgDt><Dt>2026-12-01</Dt></BookgDt>
                <NtryDtls><TxDtls><Refs><EndToEndId>E2E-9001</EndToEndId></Refs></TxDtls></NtryDtls>
              </Ntry>
              <Ntry>
                <NtryRef>REV-9002</NtryRef>
                <Amt Ccy="LYD">50.000</Amt>
                <CdtDbtInd>DBIT</CdtDbtInd>
                <BookgDt><Dt>2026-12-01</Dt></BookgDt>
              </Ntry>
            </Stmt>
          </BkToCstmrStmt>
        </Document>
        "#;
        let entries = parse_camt053(xml).expect("camt.053 parses");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].statement_amount_text(), "250.7500");
        assert_eq!(entries[0].our_reference.as_deref(), Some("E2E-9001"));
        assert_eq!(entries[0].row_type, StatementRowType::Settlement);
        assert_eq!(entries[1].our_reference.as_deref(), Some("REV-9002"));
        assert_eq!(entries[1].row_type, StatementRowType::Reversal);
    }
}
