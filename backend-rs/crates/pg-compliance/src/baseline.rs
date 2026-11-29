//! Rendering of the four provisional CBL baseline returns.
//!
//! Port of the parts of `core-back/engine/compliance/reporting/{CanonicalReportContext.ts,
//! XsdXmlGenerator.ts,baselineSchemas.ts}` that the scheduled-report worker needs:
//!
//! - [`build_context`] turns the stored draft payload into a [`CanonicalReportContext`] with the
//!   camelCase field names the bindings read (money always four decimal places);
//! - [`render_xml`] writes the STR/LTR `goAML` document of the provisional common XSD. It is a
//!   handwritten writer for that one fixed shape, not a general XSD interpreter: the generic
//!   `XsdXmlGenerator` needs the compiled XSD AST and a mapping blueprint from the database, which
//!   remain a P8 follow-up (see `PARITY.md`);
//! - [`BaselineKind`] classifies a `report_code` so the caller can pick the XML namespace and the
//!   XLSX workbook shape.
//!
//! The XML is escaped with [`crate::xml::escape_xml`]; a control character is replaced by a space
//! first because XML 1.0 cannot carry it. Nothing here files or approves a report.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};

use crate::context::{
    money4, Aggregates, CanonicalReportContext, ReportContextReport, SummaryRow, TransactionContext,
};
use crate::periods::local_date;
use crate::xml::escape_xml;

/// The provisional STR namespace (`baselineSchemas.ts` `commonXsd`).
pub const STR_NAMESPACE: &str = "urn:cbl:goaml:str:provisional";
/// The provisional LTR namespace.
pub const LTR_NAMESPACE: &str = "urn:cbl:goaml:ltr:provisional";

/// The four baseline returns the scheduled worker drafts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineKind {
    /// Suspicious-activity report (XML).
    Str,
    /// Large-transaction report (XML + supporting XLSX).
    Ltr,
    /// Monthly payment-service return (XLSX).
    PspM,
    /// Quarterly AML return (XLSX).
    AmlQ,
    /// Annual AML return (XLSX).
    AmlA,
    /// A rule the baselines do not describe (for example `INC`).
    Other,
}

impl BaselineKind {
    /// Classifies a `report_code`.
    #[must_use]
    pub fn from_report_code(report_code: &str) -> Self {
        match report_code.trim().to_ascii_uppercase().as_str() {
            "STR" => Self::Str,
            "LTR" => Self::Ltr,
            "PSP-M" | "PSPM" => Self::PspM,
            "AML-Q" | "AMLQ" => Self::AmlQ,
            "AML-A" | "AMLA" => Self::AmlA,
            _ => Self::Other,
        }
    }

    /// The XML namespace of the provisional schema, when the return has an XML baseline.
    #[must_use]
    pub const fn xml_namespace(self) -> Option<&'static str> {
        match self {
            Self::Str => Some(STR_NAMESPACE),
            Self::Ltr => Some(LTR_NAMESPACE),
            Self::PspM | Self::AmlQ | Self::AmlA | Self::Other => None,
        }
    }

    /// True when a workbook baseline exists.
    #[must_use]
    pub const fn has_workbook(self) -> bool {
        matches!(self, Self::Ltr | Self::PspM | Self::AmlQ | Self::AmlA)
    }

    /// The report code the baseline was built for.
    #[must_use]
    pub const fn report_code(self) -> &'static str {
        match self {
            Self::Str => "STR",
            Self::Ltr => "LTR",
            Self::PspM => "PSP-M",
            Self::AmlQ => "AML-Q",
            Self::AmlA => "AML-A",
            Self::Other => "",
        }
    }
}

fn as_object(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn money(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => money4(Some(text)),
        Some(Value::Number(number)) => money4(Some(&number.to_string())),
        _ => money4(None),
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

/// The `transactions` array of an LTR/STR payload.
#[must_use]
pub fn payload_transactions(payload: &Value) -> Vec<TransactionContext> {
    let sections = as_object(payload.get("sections"));
    let entries = sections
        .get("transactions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    entries
        .iter()
        .filter_map(|entry| {
            let row = entry.as_object()?;
            let id = text(row.get("id"))
                .or_else(|| text(row.get("reference")))
                .unwrap_or_default();
            if id.is_empty() {
                return None;
            }
            Some(TransactionContext {
                id: id.clone(),
                reference: text(row.get("reference")),
                provider_reference: text(row.get("providerReference")),
                gateway_reference: text(row.get("gatewayReference")),
                network_reference: text(row.get("networkReference")),
                created_at: text(row.get("createdAt")),
                date: text(row.get("date")).or_else(|| text(row.get("createdAt"))),
                status: text(row.get("status")),
                substatus: text(row.get("substatus")),
                amount: money(row.get("amount").or_else(|| row.get("requestedAmount"))),
                total_charged_amount: money(
                    row.get("totalChargedAmount").or_else(|| row.get("amount")),
                ),
                settled_amount: money(row.get("settledAmount").or_else(|| row.get("amount"))),
                currency: text(row.get("currency")),
                rail_code: text(row.get("railCode")).or_else(|| text(row.get("rail"))),
                rail_name: text(row.get("railName")),
                gateway_code: text(row.get("gatewayCode")),
                gateway_name: text(row.get("gatewayName")),
                collection_mode: text(row.get("collectionMode")),
                payer_phone: text(row.get("payerPhone")),
                payer_name: text(row.get("payerName")),
            })
        })
        .collect()
}

/// `summaryRows` of `CanonicalReportContext.ts`.
fn summary_rows(sections: &Map<String, Value>) -> Vec<SummaryRow> {
    let rails = sections
        .get("paymentsByRail")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let sum = |key: &str| -> i64 {
        rails
            .iter()
            .filter_map(|row| row.get(key))
            .filter_map(Value::as_i64)
            .sum()
    };
    let mut rows = vec![
        SummaryRow {
            metric: "Payment rails".to_owned(),
            value: i64::try_from(rails.len()).unwrap_or(i64::MAX),
        },
        SummaryRow {
            metric: "Attempts".to_owned(),
            value: sum("attempts"),
        },
        SummaryRow {
            metric: "Succeeded".to_owned(),
            value: sum("succeeded"),
        },
        SummaryRow {
            metric: "Failed".to_owned(),
            value: sum("failed"),
        },
        SummaryRow {
            metric: "Unknown".to_owned(),
            value: sum("unknown"),
        },
    ];
    if rails.is_empty() {
        let transactions = sections
            .get("transactions")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        rows.push(SummaryRow {
            metric: "Transactions".to_owned(),
            value: i64::try_from(transactions).unwrap_or(i64::MAX),
        });
    }
    rows
}

/// Builds the canonical context of a stored draft.
///
/// The worker passes the full payload (`schemaVersion`, `sections`, `pending`, …); `merchant`,
/// `wallet` and `amlCase` stay `None` because the scheduled baseline returns are not bound to one
/// merchant (the per-attempt STR is drafted by the filing path, not this worker).
#[must_use]
pub fn build_context(payload: &Value, report: ReportContextReport) -> CanonicalReportContext {
    let sections = as_object(payload.get("sections"));
    let transactions = payload_transactions(payload);
    let aggregates = Aggregates {
        summary_rows: summary_rows(&sections),
        payment_rails: sections
            .get("paymentsByRail")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        extra: sections.clone(),
        ..Aggregates::default()
    };
    CanonicalReportContext {
        institution: crate::context::InstitutionContext::default(),
        report,
        merchant: None,
        wallet: None,
        transactions,
        aml_case: None,
        indicators: payload
            .get("indicators")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        aggregates,
        narrative: as_object(payload.get("narrative")),
        pending: payload
            .get("pending")
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// XML 1.0 cannot carry most control characters; replace them rather than emit invalid bytes.
fn xml_text(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|character| {
            if character.is_control() && !matches!(character, '\t' | '\n' | '\r') {
                ' '
            } else {
                character
            }
        })
        .collect();
    escape_xml(cleaned.trim())
}

fn open(tag: &str, attributes: &str, indent: usize) -> String {
    format!("{:indent$}<{tag}{attributes}>", "", indent = indent * 2)
}

fn close(tag: &str, indent: usize) -> String {
    format!("{:indent$}</{tag}>", "", indent = indent * 2)
}

fn simple(tag: &str, value: &str, indent: usize) -> String {
    format!(
        "{:indent$}<{tag}>{}</{tag}>",
        "",
        xml_text(value),
        indent = indent * 2
    )
}

fn local_timestamp(value: &str) -> String {
    match DateTime::parse_from_rfc3339(value) {
        Ok(parsed) => {
            let local = parsed.with_timezone(&crate::periods::libya_offset());
            local.format("%Y-%m-%dT%H:%M:%S").to_string()
        }
        Err(_) => value.to_owned(),
    }
}

/// `XsdXmlGenerator` output for the provisional STR/LTR baseline.
///
/// # Errors
/// [`BaselineError::NoXmlBaseline`] when the return has no XML schema.
pub fn render_xml(
    kind: BaselineKind,
    context: &CanonicalReportContext,
) -> Result<String, BaselineError> {
    let Some(namespace) = kind.xml_namespace() else {
        return Err(BaselineError::NoXmlBaseline);
    };
    let report_code = kind.report_code();
    let report_date = context
        .report
        .period_end
        .as_deref()
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|value| local_date(value.with_timezone(&Utc)))
        .unwrap_or_else(|| Utc::now().format("%Y-%m-%d").to_string());

    let mut lines = Vec::new();
    lines.push("<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_owned());
    lines.push(format!("<report xmlns=\"{}\">", escape_xml(namespace)));
    lines.push(simple("rentity_id", &context.institution.rentity_id, 1));
    lines.push(simple(
        "submission_code",
        &context.institution.submission_code,
        1,
    ));
    lines.push(simple("report_code", report_code, 1));
    lines.push(simple("report_date", &report_date, 1));
    lines.push(simple(
        "currency_code_local",
        &context.institution.local_currency_code,
        1,
    ));
    lines.push(open("reporting_person", "", 1));
    lines.push(simple(
        "name",
        &context.institution.reporting_person_name,
        2,
    ));
    lines.push(simple(
        "email",
        &context.institution.reporting_person_email,
        2,
    ));
    lines.push(close("reporting_person", 1));
    for transaction in &context.transactions {
        lines.push(open("transaction", "", 1));
        lines.push(simple(
            "transactionnumber",
            transaction.reference.as_deref().unwrap_or(&transaction.id),
            2,
        ));
        let date = transaction
            .date
            .as_deref()
            .map(local_timestamp)
            .unwrap_or_default();
        lines.push(simple("date_transaction", &date, 2));
        lines.push(simple("amount_local", &transaction.amount, 2));
        lines.push(simple(
            "currency_code_local",
            transaction
                .currency
                .as_deref()
                .unwrap_or(&context.institution.local_currency_code),
            2,
        ));
        lines.push(simple(
            "funds_code",
            funds_code(transaction.rail_code.as_deref()),
            2,
        ));
        lines.push(simple(
            "status",
            transaction.status.as_deref().unwrap_or(""),
            2,
        ));
        if let Some(name) = context
            .merchant
            .as_ref()
            .and_then(|merchant| merchant.legal_name.as_deref())
        {
            lines.push(simple("merchant_name", name, 2));
        }
        for indicator in &context.indicators {
            let code = indicator
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !code.is_empty() {
                lines.push(simple("indicator", code, 2));
            }
        }
        lines.push(close("transaction", 1));
    }
    if let Some(reason) = context
        .aml_case
        .as_ref()
        .and_then(|aml_case| aml_case.trigger_reason.as_deref())
    {
        lines.push(simple("reason", reason, 1));
    }
    lines.push("</report>".to_owned());
    Ok(lines.join("\n"))
}

/// The provisional `rail_to_funds_code` code map of `baselineSchemas.ts`.
#[must_use]
pub fn funds_code(rail_code: Option<&str>) -> &'static str {
    match rail_code.unwrap_or_default().to_ascii_lowercase().as_str() {
        "mobicash" | "sadad" => "E_WALLET",
        "local-card" => "DEBIT_CARD",
        "bank-transfer" => "BANK_TRANSFER",
        _ => "OTHER",
    }
}

/// A baseline that cannot be rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BaselineError {
    /// The return has no XML baseline (PSP-M, AML-Q, AML-A, INC).
    #[error("report code has no baseline XML schema")]
    NoXmlBaseline,
}

/// A JSON view of the context used by the workbook builder (camelCase, money as text).
#[must_use]
pub fn context_json(context: &CanonicalReportContext) -> Value {
    serde_json::to_value(context).unwrap_or_else(|_| json!({}))
}

/// Convenience for callers that only have the transaction list: the LTR sheet rows.
#[must_use]
pub fn transaction_rows(transactions: &[TransactionContext]) -> Vec<BTreeMap<String, String>> {
    transactions
        .iter()
        .map(|transaction| {
            let mut row = BTreeMap::new();
            row.insert(
                "reference".to_owned(),
                transaction.reference.clone().unwrap_or_default(),
            );
            row.insert(
                "date".to_owned(),
                transaction.date.clone().unwrap_or_default(),
            );
            row.insert("amount".to_owned(), transaction.amount.clone());
            row.insert(
                "currency".to_owned(),
                transaction.currency.clone().unwrap_or_default(),
            );
            row.insert(
                "railCode".to_owned(),
                transaction.rail_code.clone().unwrap_or_default(),
            );
            row.insert(
                "status".to_owned(),
                transaction.status.clone().unwrap_or_default(),
            );
            row
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> ReportContextReport {
        ReportContextReport {
            id: "r-1".to_owned(),
            report_type: "LARGE_TRANSACTION".to_owned(),
            report_code: Some("LTR".to_owned()),
            authority: "CBL".to_owned(),
            period_start: Some("2026-10-31T22:00:00.000Z".to_owned()),
            period_end: Some("2026-11-01T22:00:00.000Z".to_owned()),
            period_key: Some("2026-11-01".to_owned()),
            due_at: Some("2026-11-02T22:00:00.000Z".to_owned()),
            required_output_formats: vec!["XML".to_owned(), "XLSX".to_owned()],
        }
    }

    fn payload() -> Value {
        json!({
            "schemaVersion": 1,
            "sections": {
                "transactions": [{
                    "reference": "ATT-1",
                    "date": "2026-11-01T09:30:00.000Z",
                    "amount": "15000.0000",
                    "currency": "LYD",
                    "rail": "sadad",
                    "merchantId": "m-1",
                    "status": "SUCCEEDED"
                }],
                "paymentsByRail": [{
                    "rail": "sadad",
                    "currency": "LYD",
                    "attempts": 3,
                    "succeeded": 2,
                    "failed": 1,
                    "unknown": 0
                }]
            },
            "pending": ["batchTruncatedAtLimit"]
        })
    }

    #[test]
    fn report_codes_classify_like_the_baseline_schemas() {
        assert_eq!(BaselineKind::from_report_code("STR"), BaselineKind::Str);
        assert_eq!(BaselineKind::from_report_code("ltr"), BaselineKind::Ltr);
        assert_eq!(BaselineKind::from_report_code("PSP-M"), BaselineKind::PspM);
        assert_eq!(BaselineKind::from_report_code("AML-Q"), BaselineKind::AmlQ);
        assert_eq!(BaselineKind::from_report_code("AML-A"), BaselineKind::AmlA);
        assert_eq!(BaselineKind::from_report_code("INC"), BaselineKind::Other);
        assert_eq!(BaselineKind::Str.xml_namespace(), Some(STR_NAMESPACE));
        assert_eq!(BaselineKind::Ltr.xml_namespace(), Some(LTR_NAMESPACE));
        assert!(BaselineKind::PspM.xml_namespace().is_none());
        assert!(BaselineKind::AmlA.has_workbook());
        assert!(!BaselineKind::Str.has_workbook());
    }

    #[test]
    fn the_context_reads_the_worker_payload_shape() {
        let context = build_context(&payload(), report());
        assert_eq!(context.report.report_code.as_deref(), Some("LTR"));
        assert_eq!(context.transactions.len(), 1);
        assert_eq!(context.transactions[0].reference.as_deref(), Some("ATT-1"));
        assert_eq!(context.transactions[0].amount, "15000.0000");
        assert_eq!(context.transactions[0].rail_code.as_deref(), Some("sadad"));
        assert_eq!(context.aggregates.summary_rows.len(), 5);
        assert_eq!(context.aggregates.summary_rows[1].value, 3);
        assert_eq!(context.pending, vec!["batchTruncatedAtLimit"]);
        assert!(context.aggregates.extra.contains_key("transactions"));
    }

    #[test]
    fn the_ltr_xml_has_the_exact_goaml_shape() {
        let context = build_context(&payload(), report());
        let xml = render_xml(BaselineKind::Ltr, &context).expect("LTR renders");
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<report xmlns=\""));
        assert!(xml.contains("<report xmlns=\"urn:cbl:goaml:ltr:provisional\">"));
        assert!(xml.contains("<report_code>LTR</report_code>"));
        assert!(xml.contains("<report_date>2026-11-02</report_date>"));
        assert!(xml.contains("<transactionnumber>ATT-1</transactionnumber>"));
        assert!(xml.contains("<date_transaction>2026-11-01T11:30:00</date_transaction>"));
        assert!(xml.contains("<amount_local>15000.0000</amount_local>"));
        assert!(xml.contains("<funds_code>E_WALLET</funds_code>"));
        assert!(xml.contains("<status>SUCCEEDED</status>"));
        assert!(xml.ends_with("</report>"));
    }

    #[test]
    fn the_str_xml_uses_its_own_namespace_and_escapes_content() {
        let mut payload = payload();
        payload["sections"]["transactions"][0]["reference"] = Value::String("A&B <1>".to_owned());
        let context = build_context(&payload, report());
        let xml = render_xml(BaselineKind::Str, &context).expect("STR renders");
        assert!(xml.contains("<report xmlns=\"urn:cbl:goaml:str:provisional\">"));
        assert!(xml.contains("<report_code>STR</report_code>"));
        assert!(xml.contains("A&amp;B &lt;1&gt;"));
        assert!(!xml.contains("A&B <1>"));
    }

    #[test]
    fn a_return_without_an_xml_baseline_is_refused() {
        let context = build_context(&payload(), report());
        assert_eq!(
            render_xml(BaselineKind::PspM, &context),
            Err(BaselineError::NoXmlBaseline)
        );
    }

    #[test]
    fn the_funds_code_map_is_the_provisional_one() {
        assert_eq!(funds_code(Some("mobicash")), "E_WALLET");
        assert_eq!(funds_code(Some("local-card")), "DEBIT_CARD");
        assert_eq!(funds_code(Some("bank-transfer")), "BANK_TRANSFER");
        assert_eq!(funds_code(Some("edfali")), "OTHER");
        assert_eq!(funds_code(None), "OTHER");
    }
}
