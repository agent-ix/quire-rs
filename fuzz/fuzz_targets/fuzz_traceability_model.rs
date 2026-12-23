#![no_main]
//! NFR-011 fuzz target — a module's `traceability:` declaration: reading,
//! validating and binding a source file with whatever patterns it declares.

use libfuzzer_sys::fuzz_target;
use quire_rs::symbols::{extract_file, trace::bind};
use quire_rs::traceability::{SourceLanguage, TraceabilityModel};

const SOURCE: &str = "/// Implements: FR-002\nfn production() {}\n\n\
    #[trace(\"FR-001-AC-1\", \"FR-001-AC-2\")]\n#[test]\nfn proves() { assert!(true); }\n";

fuzz_target!(|data: &[u8]| {
    let Ok(model) = serde_yaml::from_slice::<TraceabilityModel>(data) else {
        return;
    };
    assert_eq!(model.validate(), model.validate());
    let extraction = extract_file("a.rs", SourceLanguage::Rust, SOURCE);
    let graph = bind(&extraction, &model);
    for relation in &graph.verifies {
        assert_eq!(relation.symbol, "proves", "production code verifies");
        assert!(SOURCE.contains(&relation.trace_id), "{relation:?}");
    }
    assert_eq!(bind(&extraction, &model), graph);
});
