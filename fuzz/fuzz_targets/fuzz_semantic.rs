#![no_main]
//! NFR-011 fuzz target — semantic extraction of fields, clauses, operations and
//! the model from one document: every diagnostic points into the document, and
//! a second run answers the same.

#[path = "../support/mod.rs"]
mod support;

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use quire_rs::semantic::RequiredSections;
use quire_rs::{extract_semantic, BundleIndex, Registry, SemanticContext};

fn context() -> &'static SemanticContext {
    static CONTEXT: OnceLock<SemanticContext> = OnceLock::new();
    CONTEXT.get_or_init(|| {
        let module = support::repository("crates/quire-fixtures/fixtures/module-ok");
        let registry = Registry::load_module(&module).expect("load the semantic fixture");
        let module = registry
            .semantic_module("spec-objects-fixture")
            .expect("the fixture declares a semantic module")
            .clone();
        SemanticContext::new(module, "spec/entity.md", BundleIndex::default())
            .with_source_identity("ix://agent-ix/fixture/spec")
    })
}

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    let required = RequiredSections::default();
    let extraction = extract_semantic(input, context(), &required);
    let lines = input.split('\n').count();
    for diagnostic in &extraction.diagnostics {
        assert!(
            diagnostic
                .line
                .is_none_or(|line| (1..=lines).contains(&line)),
            "{diagnostic:?} is not inside a document of {lines} lines"
        );
    }
    assert_eq!(extract_semantic(input, context(), &required), extraction);
});
