use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::extract::{dsl::ExtractionDsl, extract};
use quire_rs::parse_document;
use serde::Deserialize;
use serde_json::Value as JsonValue;
use serde_yaml::Value as YamlValue;

const CORPUS_ROOT: &str = "tests/fixtures/fr011-body-extraction";
const MODULES: [&str; 5] = [
    "architecture",
    "business",
    "enterprise",
    "operational",
    "security",
];

#[derive(Deserialize)]
struct ReferenceRecords {
    records: BTreeMap<String, Vec<JsonValue>>,
}

#[trace("FR-011-AC-5")]
#[test]
fn tier2_records_match_the_independent_python_reference_for_every_module_dsl() {
    let corpus_root = Path::new(env!("CARGO_MANIFEST_DIR")).join(CORPUS_ROOT);
    let reference: ReferenceRecords = serde_json::from_slice(
        &fs::read(corpus_root.join("python-reference-records.json"))
            .expect("read reference outputs"),
    )
    .expect("parse reference outputs");

    let mut evaluated = BTreeSet::new();
    for module in MODULES {
        let module_root = corpus_root.join("modules").join(module);
        let manifest: YamlValue = serde_yaml::from_slice(
            &fs::read(module_root.join("manifest.yaml")).expect("read module manifest"),
        )
        .expect("parse module manifest");
        let object_types = manifest
            .get("object_types")
            .and_then(YamlValue::as_sequence)
            .expect("manifest object_types sequence");
        for object_type in object_types {
            let name = object_type
                .get("name")
                .and_then(YamlValue::as_str)
                .expect("object type name");
            let qualified_name = format!("{module}::{name}");
            let dsl: ExtractionDsl = serde_yaml::from_value(
                object_type
                    .get("body_extraction")
                    .expect("body_extraction DSL")
                    .clone(),
            )
            .expect("parse body_extraction DSL");
            let source =
                fs::read_to_string(module_root.join(format!("generated/parity_{name}.md")))
                    .unwrap_or_else(|error| panic!("read input for {qualified_name}: {error}"));
            let actual = extract(&parse_document(&source), &dsl)
                .unwrap_or_else(|error| panic!("extract {qualified_name}: {error}"));
            let expected = reference
                .records
                .get(&qualified_name)
                .unwrap_or_else(|| panic!("missing oracle output: {qualified_name}"));
            assert_eq!(
                serde_json::to_value(actual.records).expect("serialize extracted records"),
                serde_json::to_value(expected).expect("serialize expected records"),
                "Tier 2 output differs from Python reference for {qualified_name}"
            );
            evaluated.insert(qualified_name);
        }
    }

    assert_eq!(
        evaluated,
        reference.records.keys().cloned().collect(),
        "every reference record belongs to an evaluated DSL"
    );
}
