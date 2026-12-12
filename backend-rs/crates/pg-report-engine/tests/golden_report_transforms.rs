//! Golden vectors for the report-engine transform pipeline (`report-transforms.json`).
//!
//! Generated from `core-back/lib/reportEngineSdk/compiler/TransformPipelineExecutor.ts`. Each case
//! is the full dataset map after `executeTransformPipeline`, so decimal strings, insertion order and
//! the COMPARE_WITH_ASSET flags are all asserted.

use std::collections::BTreeMap;

use pg_report_engine::spec::TransformSpec;
use pg_report_engine::transform::{execute_transform_pipeline, DatasetMap};
use serde::Deserialize;
use serde_json::{Map, Value};

const VECTOR: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/golden-vectors/report-transforms.json"
));

#[derive(Deserialize)]
struct File {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    datasets: Value,
    transforms: Vec<TransformSpec>,
    #[serde(default)]
    assets: BTreeMap<String, Vec<Map<String, Value>>>,
    expected: Value,
}

#[test]
fn every_report_transform_matches_the_typescript_executor() {
    let file: File = serde_json::from_str(VECTOR).expect("report transform vectors");
    assert_eq!(file.cases.len(), 11);
    for case in file.cases {
        let datasets: DatasetMap =
            serde_json::from_value(case.datasets.clone()).expect("dataset map");
        let actual = execute_transform_pipeline(&datasets, &case.transforms, &case.assets)
            .unwrap_or_else(|error| panic!("{}: {error}", case.id));
        assert_eq!(actual.to_json(), case.expected, "{}", case.id);
    }
}
