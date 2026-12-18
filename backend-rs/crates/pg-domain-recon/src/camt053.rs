//! ISO 20022 `camt.053` XML statement parser (`E-F12`).
//!
//! Minimal, namespace-aware scanner: extracts `<Ntry>` (any namespace prefix) statement entries,
//! `<Amt Ccy="...">`, `<CdtDbtInd>` (`CRDT`/`DBIT`), `<Dt>` and `<NtryRef>` / `<EndToEndId>` into
//! normalized [`StatementLine`] rows. It is intentionally not a full XML/XSD validator: FIU XSD
//! validation belongs to the reporting engine (`pg-compliance`); malformed numeric/date fields are
//! rejected with typed [`ReconError`] values instead of being coerced to zero or silently dropped.

#![forbid(unsafe_code)]

use crate::amount::{parse_amount, ReconError};
use crate::date::parse_statement_date;
use crate::statement::{StatementLine, StatementRowType};

/// Parse an ISO 20022 `camt.053` XML document into normalized [`StatementLine`] entries.
pub fn parse_camt053(xml: &str) -> Result<Vec<StatementLine>, ReconError> {
    let mut lines = Vec::new();
    let mut cursor = 0usize;
    while let Some((content_start, _tag_start, self_closing)) = find_open_tag(xml, cursor, "Ntry") {
        if self_closing {
            cursor = content_start;
            continue;
        }
        let Some((content_end, after_close)) = find_close_tag(xml, content_start, "Ntry") else {
            return Err(ReconError::InvalidAmount(
                "camt.053 <Ntry> is not closed".to_owned(),
            ));
        };
        let entry_xml = xml.get(content_start..content_end).unwrap_or_default();
        cursor = after_close;

        let (ccy, amount_str) = extract_amt(entry_xml)
            .ok_or_else(|| ReconError::InvalidAmount("camt.053 <Ntry> missing <Amt>".to_owned()))?;
        let amount = parse_amount(amount_str.trim())?;
        let cdt_dbt = extract_tag_text(entry_xml, "CdtDbtInd")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("CRDT");
        let row_type = if cdt_dbt.eq_ignore_ascii_case("DBIT") {
            StatementRowType::Reversal
        } else {
            StatementRowType::Settlement
        };
        let mut sl =
            StatementLine::new(amount, rust_decimal::Decimal::ZERO).with_row_type(row_type);
        if let Some(c) = ccy {
            sl = sl.with_currency(c);
        }
        if let Some(dt_raw) = extract_tag_text(entry_xml, "Dt") {
            let trimmed = dt_raw.trim();
            if !trimmed.is_empty() {
                let date = parse_statement_date(trimmed, None)?;
                sl = sl.with_occurred_on(date);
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

/// Local XML name without a namespace prefix (`ns:Ntry` -> `Ntry`).
fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Finds the next opening tag whose local name is `local`.
///
/// Returns `(content_start, tag_start, self_closing)`: byte offset right after `>`, byte offset of
/// `<`, and whether the tag ended with `/>`. Comments, processing instructions, CDATA, doctypes
/// and closing tags are skipped.
fn find_open_tag(xml: &str, from: usize, local: &str) -> Option<(usize, usize, bool)> {
    let bytes = xml.as_bytes();
    let mut index = from;
    while index < bytes.len() {
        let relative = xml.get(index..)?.find('<')?;
        let start = index + relative;
        let rest = xml.get(start..)?;
        if rest.starts_with("<!--") {
            index = rest.find("-->").map(|end| start + end + 3)?;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            index = rest.find("]]>").map(|end| start + end + 3)?;
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            index = rest.find('>').map(|end| start + end + 1)?;
            continue;
        }
        if rest.starts_with("</") {
            index = rest.find('>').map(|end| start + end + 1)?;
            continue;
        }
        let name_start = start + 1;
        let name_end = xml
            .get(name_start..)?
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .map(|offset| name_start + offset)?;
        let name = xml.get(name_start..name_end)?;
        let gt = find_tag_end(xml, name_end)?;
        if local_name(name) == local {
            let attrs = xml.get(name_end..gt)?;
            let self_closing = attrs.trim_end().ends_with('/');
            return Some((gt + 1, start, self_closing));
        }
        index = gt + 1;
    }
    None
}

/// Finds the next closing tag with local name `local`; returns `(content_end, after_close)`.
fn find_close_tag(xml: &str, from: usize, local: &str) -> Option<(usize, usize)> {
    let mut index = from;
    while let Some(relative) = xml.get(index..)?.find("</") {
        let start = index + relative;
        let name_start = start + 2;
        let name_end = xml
            .get(name_start..)?
            .find(|c: char| c.is_whitespace() || c == '>')
            .map(|offset| name_start + offset)?;
        let name = xml.get(name_start..name_end)?;
        let gt = find_tag_end(xml, name_end)?;
        if local_name(name) == local {
            return Some((start, gt + 1));
        }
        index = gt + 1;
    }
    None
}

/// Finds the closing `>` of a tag, respecting quoted attribute values.
fn find_tag_end(xml: &str, from: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (offset, character) in xml.get(from..)?.char_indices() {
        match (quote, character) {
            (Some(active), current) if current == active => quote = None,
            (None, '"' | '\'') => quote = Some(character),
            (None, '>') => return Some(from + offset),
            _ => {}
        }
    }
    None
}

fn extract_tag_text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let (content_start, _tag_start, self_closing) = find_open_tag(xml, 0, tag)?;
    if self_closing {
        return None;
    }
    let (content_end, _after_close) = find_close_tag(xml, content_start, tag)?;
    xml.get(content_start..content_end)
}

fn extract_amt(xml: &str) -> Option<(Option<&str>, &str)> {
    let (content_start, tag_start, self_closing) = find_open_tag(xml, 0, "Amt")?;
    if self_closing {
        return None;
    }
    let (content_end, _after_close) = find_close_tag(xml, content_start, "Amt")?;
    let gt = find_tag_end(xml, tag_start + 1)?;
    let attrs = xml.get(tag_start + 1..gt)?;
    let ccy = attribute(attrs, "Ccy");
    let amount = xml.get(content_start..content_end)?;
    Some((ccy, amount))
}

fn attribute<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let bytes = attrs.as_bytes();
    let needle = name.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        // Attribute names are separated from their value by `=` (with optional whitespace).
        if bytes.get(index..index + needle.len()) == Some(needle) {
            let before_ok = index == 0
                || bytes
                    .get(index.wrapping_sub(1))
                    .is_some_and(|byte| byte.is_ascii_whitespace());
            let mut cursor = index + needle.len();
            while bytes
                .get(cursor)
                .is_some_and(|byte| byte.is_ascii_whitespace())
            {
                cursor += 1;
            }
            if before_ok && bytes.get(cursor) == Some(&b'=') {
                cursor += 1;
                while bytes
                    .get(cursor)
                    .is_some_and(|byte| byte.is_ascii_whitespace())
                {
                    cursor += 1;
                }
                let quote = *bytes.get(cursor)?;
                if quote == b'"' || quote == b'\'' {
                    let value_start = cursor + 1;
                    let value_end = attrs
                        .get(value_start..)?
                        .find(|c: char| c as u32 == u32::from(quote))?;
                    return attrs.get(value_start..value_start + value_end);
                }
            }
        }
        index += 1;
    }
    None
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

    #[test]
    fn parses_namespaced_tags_and_rejects_malformed_values() {
        let xml = r#"
        <ns:Document xmlns:ns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08">
          <ns:BkToCstmrStmt><ns:Stmt>
            <ns:Ntry>
              <ns:NtryRef>NS-1</ns:NtryRef>
              <ns:Amt Ccy='USD'>10.5</ns:Amt>
              <ns:CdtDbtInd>CRDT</ns:CdtDbtInd>
              <ns:BookgDt><ns:Dt>2026-12-02</ns:Dt></ns:BookgDt>
            </ns:Ntry>
          </ns:Stmt></ns:BkToCstmrStmt>
        </ns:Document>
        "#;
        let entries = parse_camt053(xml).expect("namespaced");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].statement_amount_text(), "10.5000");
        assert_eq!(entries[0].currency.as_deref(), Some("USD"));
        assert_eq!(entries[0].our_reference.as_deref(), Some("NS-1"));

        let bad_amount = "<Ntry><Amt Ccy=\"LYD\">abc</Amt></Ntry>";
        assert!(matches!(
            parse_camt053(bad_amount),
            Err(ReconError::InvalidAmount(_))
        ));
        let bad_date =
            "<Ntry><Amt Ccy=\"LYD\">1.0</Amt><BookgDt><Dt>not-a-date</Dt></BookgDt></Ntry>";
        assert!(matches!(
            parse_camt053(bad_date),
            Err(ReconError::UnparsableDate(_) | ReconError::InvalidDateFormat(_))
        ));
        let unclosed = "<Ntry><Amt Ccy=\"LYD\">1.0</Amt>";
        assert!(parse_camt053(unclosed).is_err());
    }
}
