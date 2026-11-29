//! The provisional CBL baseline schema seeds.
//!
//! Port of `core-back/engine/compliance/reporting/baselineSchemas.ts` (the eight seeded schemas and
//! their default bindings). The scheduled-report worker and the admin `generate-output` route call
//! [`seeds`] to make sure a fresh database has a provisional STR/LTR XML schema, the PSP-M/AML-Q/
//! AML-A workbooks, the LTR supporting workbook and the INC narrative document.
//!
//! The XSD text and mapping blueprint are byte-for-byte the TypeScript sources (the definition
//! hash must agree with the running TypeScript service during shadow parity). The workbook and
//! DOCX definitions are the exact `JSON.stringify` payload of the TypeScript seed, including key
//! order (`serde_json` runs with `preserve_order`).

use serde_json::{json, Value};

use crate::xml::compile_schema;

/// One seeded baseline schema.
#[derive(Debug, Clone, PartialEq)]
pub struct BaselineSchemaSeed {
    /// `seedKey` (the idempotency key).
    pub seed_key: String,
    /// `authority`.
    pub authority: String,
    /// `ReportingType` wire value.
    pub report_type: String,
    /// `reportCode`.
    pub report_code: String,
    /// `XML`, `XLSX` or `DOCX`.
    pub format: String,
    /// `schemaCode`.
    pub schema_code: String,
    /// `name`.
    pub name: String,
    /// `version`.
    pub version: i32,
    /// `status`.
    pub status: String,
    /// `definitionText`.
    pub definition_text: String,
    /// `compiledDefinitionJson`.
    pub compiled: Value,
    /// `mappingBlueprintJson`.
    pub mapping: Value,
}

/// The provisional goAML namespace of a report code.
#[must_use]
pub fn namespace_for(report_code: &str) -> Option<&'static str> {
    match report_code {
        "STR" => Some("urn:cbl:goaml:str:provisional"),
        "LTR" => Some("urn:cbl:goaml:ltr:provisional"),
        _ => None,
    }
}

/// `commonXsd(rootTargetNamespace)`.
#[must_use]
pub fn common_xsd(namespace: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"
           targetNamespace="{namespace}"
           elementFormDefault="qualified">
  <xs:element name="report">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="rentity_id" type="xs:string" minOccurs="1"/>
        <xs:element name="submission_code" type="xs:string" minOccurs="1"/>
        <xs:element name="report_code" type="xs:string" minOccurs="1"/>
        <xs:element name="report_date" type="xs:date" minOccurs="1"/>
        <xs:element name="currency_code_local" type="xs:string" minOccurs="1"/>
        <xs:element name="reporting_person" minOccurs="1">
          <xs:complexType>
            <xs:sequence>
              <xs:element name="name" type="xs:string" minOccurs="1"/>
              <xs:element name="email" type="xs:string" minOccurs="0"/>
            </xs:sequence>
          </xs:complexType>
        </xs:element>
        <xs:element name="transaction" minOccurs="1" maxOccurs="unbounded">
          <xs:complexType>
            <xs:sequence>
              <xs:element name="transactionnumber" type="xs:string" minOccurs="1"/>
              <xs:element name="date_transaction" type="xs:dateTime" minOccurs="1"/>
              <xs:element name="amount_local" type="xs:decimal" minOccurs="1"/>
              <xs:element name="currency_code_local" type="xs:string" minOccurs="1"/>
              <xs:element name="funds_code" type="xs:string" minOccurs="1"/>
              <xs:element name="status" type="xs:string" minOccurs="1"/>
              <xs:element name="merchant_name" type="xs:string" minOccurs="0"/>
              <xs:element name="indicator" type="xs:string" minOccurs="0" maxOccurs="unbounded"/>
            </xs:sequence>
          </xs:complexType>
        </xs:element>
        <xs:element name="reason" type="xs:string" minOccurs="0"/>
      </xs:sequence>
    </xs:complexType>
  </xs:element>
</xs:schema>"#
    )
}

/// `mapping(reportCode)`.
#[must_use]
pub fn mapping(report_code: &str) -> Value {
    json!({
        "schemaVersion": 1,
        "repeatingNodes": [
            { "xsdPath": "/report/transaction", "repeatOverContextPath": "transactions", "itemAlias": "tx" },
            { "xsdPath": "/report/transaction/indicator", "repeatOverContextPath": "indicators", "itemAlias": "indicator" }
        ],
        "fieldBindings": [
            { "xsdPath": "/report/rentity_id", "sourceKind": "CONTEXT_PATH", "contextPath": "institution.rentityId" },
            { "xsdPath": "/report/submission_code", "sourceKind": "CONTEXT_PATH", "contextPath": "institution.submissionCode" },
            { "xsdPath": "/report/report_code", "sourceKind": "CONSTANT", "constantValue": report_code },
            {
                "xsdPath": "/report/report_date",
                "sourceKind": "CONTEXT_PATH",
                "contextPath": "report.periodEnd",
                "transforms": [{ "op": "format_date", "args": ["YYYY-MM-DD", "Africa/Tripoli"] }]
            },
            { "xsdPath": "/report/currency_code_local", "sourceKind": "CONTEXT_PATH", "contextPath": "institution.localCurrencyCode" },
            { "xsdPath": "/report/reporting_person/name", "sourceKind": "CONTEXT_PATH", "contextPath": "institution.reportingPersonName" },
            { "xsdPath": "/report/reporting_person/email", "sourceKind": "CONTEXT_PATH", "contextPath": "institution.reportingPersonEmail" },
            { "xsdPath": "/report/transaction/transactionnumber", "sourceKind": "CONTEXT_PATH", "contextPath": "tx.reference" },
            {
                "xsdPath": "/report/transaction/date_transaction",
                "sourceKind": "CONTEXT_PATH",
                "contextPath": "tx.date",
                "transforms": [{ "op": "format_date", "args": ["YYYY-MM-DDTHH:mm:ss", "Africa/Tripoli"] }]
            },
            {
                "xsdPath": "/report/transaction/amount_local",
                "sourceKind": "CONTEXT_PATH",
                "contextPath": "tx.amount",
                "transforms": [{ "op": "format_decimal", "args": [4] }]
            },
            { "xsdPath": "/report/transaction/currency_code_local", "sourceKind": "CONTEXT_PATH", "contextPath": "tx.currency" },
            {
                "xsdPath": "/report/transaction/funds_code",
                "sourceKind": "CODE_MAP",
                "contextPath": "tx.railCode",
                "codeMapKey": "rail_to_funds_code"
            },
            { "xsdPath": "/report/transaction/status", "sourceKind": "CONTEXT_PATH", "contextPath": "tx.status" },
            { "xsdPath": "/report/transaction/merchant_name", "sourceKind": "CONTEXT_PATH", "contextPath": "merchant.legalName" },
            {
                "xsdPath": "/report/transaction/indicator",
                "sourceKind": "CONTEXT_PATH",
                "contextPath": "indicator.code",
                "condition": { "contextPath": "indicator.code", "operator": "NOT_EMPTY" }
            },
            {
                "xsdPath": "/report/reason",
                "sourceKind": "CONTEXT_PATH",
                "contextPath": "amlCase.triggerReason",
                "condition": { "contextPath": "amlCase.triggerReason", "operator": "NOT_EMPTY" }
            }
        ],
        "codeMaps": {
            "rail_to_funds_code": {
                "description": "Internal rail code to the provisional goAML funds code",
                "mappings": {
                    "mobicash": "E_WALLET",
                    "sadad": "E_WALLET",
                    "local-card": "DEBIT_CARD",
                    "bank-transfer": "BANK_TRANSFER"
                },
                "defaultFallback": "OTHER"
            }
        },
        "assertions": []
    })
}

fn xlsx(sheets: Value, narrative_sections: Option<Value>) -> Value {
    let mut object = serde_json::Map::new();
    object.insert("schemaVersion".to_owned(), json!(1));
    object.insert("mode".to_owned(), json!("GENERATED"));
    object.insert("sheets".to_owned(), sheets);
    if let Some(sections) = narrative_sections {
        object.insert("narrativeSections".to_owned(), sections);
    }
    Value::Object(object)
}

fn psp_m() -> Value {
    xlsx(
        json!([
            {
                "name": "Summary",
                "order": 0,
                "columns": [
                    { "key": "metric", "header": "Metric", "type": "string" },
                    { "key": "value", "header": "Value", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.summaryRows" }
            },
            {
                "name": "Payments by rail",
                "order": 1,
                "columns": [
                    { "key": "rail", "header": "Rail", "type": "string", "required": true },
                    { "key": "currency", "header": "Currency", "type": "string", "required": true },
                    { "key": "attempts", "header": "Attempts", "type": "number" },
                    { "key": "succeeded", "header": "Succeeded", "type": "number" },
                    { "key": "failed", "header": "Failed", "type": "number" },
                    { "key": "unknown", "header": "Unknown", "type": "number" },
                    { "key": "successRate", "header": "Success rate", "type": "string" },
                    { "key": "valueSucceeded", "header": "Value succeeded", "type": "string" }
                ],
                "rows": { "repeatOver": "aggregates.paymentRails" }
            },
            {
                "name": "Refunds",
                "order": 2,
                "columns": [
                    { "key": "key", "header": "State", "type": "string", "required": true },
                    { "key": "currency", "header": "Currency", "type": "string" },
                    { "key": "count", "header": "Count", "type": "number" },
                    { "key": "amount", "header": "Amount", "type": "string" }
                ],
                "rows": { "repeatOver": "aggregates.refundsRows" }
            },
            {
                "name": "Disputes opened",
                "order": 3,
                "columns": [
                    { "key": "key", "header": "Status", "type": "string", "required": true },
                    { "key": "currency", "header": "Currency", "type": "string" },
                    { "key": "count", "header": "Count", "type": "number" },
                    { "key": "amount", "header": "Amount", "type": "string" }
                ],
                "rows": { "repeatOver": "aggregates.disputesOpenedRows" }
            },
            {
                "name": "Cash-outs",
                "order": 4,
                "columns": [
                    { "key": "key", "header": "State", "type": "string", "required": true },
                    { "key": "currency", "header": "Currency", "type": "string" },
                    { "key": "count", "header": "Count", "type": "number" },
                    { "key": "amount", "header": "Amount", "type": "string" }
                ],
                "rows": { "repeatOver": "aggregates.cashoutsRows" }
            },
            {
                "name": "Merchants",
                "order": 5,
                "columns": [
                    { "key": "key", "header": "Status", "type": "string", "required": true },
                    { "key": "count", "header": "Count", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.merchantStatusRows" }
            },
            {
                "name": "Funds position",
                "order": 6,
                "columns": [
                    { "key": "accountType", "header": "Account type", "type": "string", "required": true },
                    { "key": "currency", "header": "Currency", "type": "string", "required": true },
                    { "key": "balance", "header": "Balance", "type": "string" }
                ],
                "rows": { "repeatOver": "aggregates.fundsRows" }
            }
        ]),
        None,
    )
}

fn aml_q() -> Value {
    xlsx(
        json!([
            {
                "name": "Summary",
                "order": 0,
                "columns": [
                    { "key": "metric", "header": "Metric", "type": "string" },
                    { "key": "value", "header": "Value", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.summaryRows" }
            },
            {
                "name": "Screenings",
                "order": 1,
                "columns": [
                    { "key": "key", "header": "Result", "type": "string", "required": true },
                    { "key": "count", "header": "Count", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.screeningRows" }
            },
            {
                "name": "AML cases",
                "order": 2,
                "columns": [
                    { "key": "key", "header": "Status", "type": "string", "required": true },
                    { "key": "count", "header": "Count", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.amlCaseRows" }
            },
            {
                "name": "KYB",
                "order": 3,
                "columns": [
                    { "key": "key", "header": "KYB status", "type": "string", "required": true },
                    { "key": "count", "header": "Count", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.kybRows" }
            }
        ]),
        None,
    )
}

fn aml_a() -> Value {
    xlsx(
        json!([
            {
                "name": "Summary",
                "order": 0,
                "columns": [
                    { "key": "metric", "header": "Metric", "type": "string" },
                    { "key": "value", "header": "Value", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.summaryRows" }
            },
            {
                "name": "AML cases",
                "order": 1,
                "columns": [
                    { "key": "key", "header": "Status", "type": "string", "required": true },
                    { "key": "count", "header": "Count", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.amlCaseRows" }
            },
            {
                "name": "Risk tiers",
                "order": 2,
                "columns": [
                    { "key": "key", "header": "Risk tier", "type": "string", "required": true },
                    { "key": "count", "header": "Count", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.riskTierRows" }
            },
            {
                "name": "KYB",
                "order": 3,
                "columns": [
                    { "key": "key", "header": "KYB status", "type": "string", "required": true },
                    { "key": "count", "header": "Count", "type": "number" }
                ],
                "rows": { "repeatOver": "aggregates.kybRows" }
            }
        ]),
        Some(json!([
            { "key": "riskAssessment", "title": "Risk assessment", "required": true, "maxLength": 8000 },
            { "key": "policyAndControlChanges", "title": "Policy and control changes", "required": true, "maxLength": 8000 },
            { "key": "auditFindings", "title": "Audit findings", "required": true, "maxLength": 8000 }
        ])),
    )
}

fn ltr_xlsx() -> Value {
    xlsx(
        json!([
            {
                "name": "Transactions",
                "order": 0,
                "columns": [
                    { "key": "reference", "header": "Reference", "type": "string", "required": true },
                    { "key": "date", "header": "Date", "type": "date" },
                    { "key": "amount", "header": "Amount", "type": "string" },
                    { "key": "currency", "header": "Currency", "type": "string" },
                    { "key": "railCode", "header": "Rail", "type": "string" },
                    { "key": "merchantId", "header": "Merchant", "type": "string" },
                    { "key": "status", "header": "Status", "type": "string" }
                ],
                "rows": { "repeatOver": "transactions" }
            }
        ]),
        None,
    )
}

fn incident_docx() -> Value {
    json!({
        "schemaVersion": 1,
        "mode": "DOCX",
        "title": "Operational incident report",
        "subtitle": "Confidential — provisional CBL format",
        "sections": [
            { "key": "summary", "title": "Incident summary", "required": true },
            { "key": "impact", "title": "Impact assessment", "required": true },
            { "key": "rootCause", "title": "Root cause" },
            { "key": "response", "title": "Response and containment" },
            { "key": "remediation", "title": "Corrective actions and lessons learned", "required": true }
        ],
        "tables": [{
            "title": "Timeline",
            "rowsPath": "timeline",
            "columns": [
                { "key": "occurredAt", "header": "Time" },
                { "key": "type", "header": "Event" },
                { "key": "summary", "header": "Detail" }
            ]
        }]
    })
}

fn definition_text(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// Every seeded baseline schema, in the TypeScript order (STR, LTR XML, PSP-M, AML-Q, AML-A, INC, LTR XLSX).
///
/// # Panics
/// The embedded provisional XSD cannot fail to compile (it is the same whitelisted subset the
/// compiler tests cover).
#[must_use]
pub fn seeds() -> Vec<BaselineSchemaSeed> {
    let mut output = Vec::with_capacity(7);
    for (report_code, seed_key, schema_code, name, report_type) in [
        (
            "STR",
            "baseline:cbl:str:xml:v1",
            "cbl-goaml-str-v1",
            "CBL goAML STR (provisional)",
            "SUSPICIOUS_ACTIVITY",
        ),
        (
            "LTR",
            "baseline:cbl:ltr:xml:v1",
            "cbl-goaml-ltr-v1",
            "CBL goAML LTR (provisional)",
            "LARGE_TRANSACTION",
        ),
    ] {
        let namespace = namespace_for(report_code).unwrap_or_default();
        let text = common_xsd(namespace);
        let compiled = compile_schema(&text)
            .map(|schema| serde_json::to_value(schema).unwrap_or(Value::Null))
            .unwrap_or(Value::Null);
        output.push(BaselineSchemaSeed {
            seed_key: seed_key.to_owned(),
            authority: "CBL".to_owned(),
            report_type: report_type.to_owned(),
            report_code: report_code.to_owned(),
            format: "XML".to_owned(),
            schema_code: schema_code.to_owned(),
            name: name.to_owned(),
            version: 1,
            status: "PROVISIONAL".to_owned(),
            definition_text: text,
            compiled,
            mapping: mapping(report_code),
        });
    }
    for (seed_key, schema_code, name, report_code, definition) in [
        (
            "baseline:cbl:psp-m:xlsx:v1",
            "cbl-psp-m-v1",
            "CBL PSP monthly return (provisional)",
            "PSP-M",
            psp_m(),
        ),
        (
            "baseline:cbl:aml-q:xlsx:v1",
            "cbl-aml-q-v1",
            "CBL AML quarterly return (provisional)",
            "AML-Q",
            aml_q(),
        ),
        (
            "baseline:cbl:aml-a:xlsx:v1",
            "cbl-aml-a-v1",
            "CBL AML annual return (provisional)",
            "AML-A",
            aml_a(),
        ),
    ] {
        output.push(BaselineSchemaSeed {
            seed_key: seed_key.to_owned(),
            authority: "CBL".to_owned(),
            report_type: "PERIODIC_RETURN".to_owned(),
            report_code: report_code.to_owned(),
            format: "XLSX".to_owned(),
            schema_code: schema_code.to_owned(),
            name: name.to_owned(),
            version: 1,
            status: "PROVISIONAL".to_owned(),
            definition_text: definition_text(&definition),
            compiled: definition,
            mapping: json!({ "schemaVersion": 1 }),
        });
    }
    let docx = incident_docx();
    output.push(BaselineSchemaSeed {
        seed_key: "baseline:cbl:inc:docx:v1".to_owned(),
        authority: "CBL".to_owned(),
        report_type: "INCIDENT".to_owned(),
        report_code: "INC".to_owned(),
        format: "DOCX".to_owned(),
        schema_code: "cbl-incident-docx-v1".to_owned(),
        name: "CBL operational incident report (provisional)".to_owned(),
        version: 1,
        status: "PROVISIONAL".to_owned(),
        definition_text: definition_text(&docx),
        compiled: docx,
        mapping: json!({ "schemaVersion": 1 }),
    });
    let ltr = ltr_xlsx();
    output.push(BaselineSchemaSeed {
        seed_key: "baseline:cbl:ltr:xlsx:v1".to_owned(),
        authority: "CBL".to_owned(),
        report_type: "LARGE_TRANSACTION".to_owned(),
        report_code: "LTR".to_owned(),
        format: "XLSX".to_owned(),
        schema_code: "cbl-goaml-ltr-xlsx-v1".to_owned(),
        name: "CBL LTR supporting workbook (provisional)".to_owned(),
        version: 1,
        status: "PROVISIONAL".to_owned(),
        definition_text: definition_text(&ltr),
        compiled: ltr,
        mapping: json!({ "schemaVersion": 1 }),
    });
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seed_list_matches_the_typescript_order_and_codes() {
        let seeds = seeds();
        assert_eq!(seeds.len(), 7);
        let codes: Vec<&str> = seeds.iter().map(|seed| seed.report_code.as_str()).collect();
        assert_eq!(
            codes,
            vec!["STR", "LTR", "PSP-M", "AML-Q", "AML-A", "INC", "LTR"]
        );
        assert_eq!(seeds[0].format, "XML");
        assert_eq!(seeds[0].compiled["rootElement"]["name"], "report");
        assert_eq!(seeds[2].format, "XLSX");
        assert_eq!(seeds[5].format, "DOCX");
    }

    #[test]
    fn the_xsd_definition_round_trips_through_the_compiler() {
        let seed = &seeds()[0];
        let compiled = compile_schema(&seed.definition_text).expect("compiles");
        assert_eq!(
            compiled.target_namespace.as_deref(),
            Some("urn:cbl:goaml:str:provisional")
        );
        let mapping = crate::generator::Blueprint::from_value(&seed.mapping);
        assert_eq!(mapping.field_bindings.len(), 16);
        assert!(mapping.code_maps.contains_key("rail_to_funds_code"));
    }

    #[test]
    fn the_workbook_definition_is_the_typescript_json() {
        let seed = &seeds()[2];
        assert!(seed.definition_text.starts_with(
            "{\"schemaVersion\":1,\"mode\":\"GENERATED\",\"sheets\":[{\"name\":\"Summary\""
        ));
        assert!(seed.compiled["sheets"]
            .as_array()
            .is_some_and(|sheets| sheets.len() == 7));
    }
}
