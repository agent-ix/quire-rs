#![no_main]
//! NFR-011 fuzz target — one requirement document and one Rust file through
//! coverage and the strict decision. A line `%%%%` separates the two.
//!
//! The totals are the count of the minted targets, nothing is backed without a
//! verifying symbol, and a strict run passes only when there is a target, no row
//! that must be backed is unbacked, no status is contradicted and no row or input
//! is left out of the counts.

#[path = "../support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use quire_rs::corpus::walk::{LoadedDocument, RepoLoad};
use quire_rs::evidence::{strict_decision, WaiverPolicy};
use quire_rs::symbols::{extract_file, trace::bind};
use quire_rs::traceability::SourceLanguage;
use quire_rs::{compute_coverage, parse_document, validate_document, Registry, Spec};

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let module = support::repository("tests/fixtures/traceability/iso-obligations");
        Registry::load_module(&module).expect("load the traceability fixture")
    })
}

fn judge(text: &str, source: &str) {
    let registry = registry();
    let document = parse_document(text);
    let field = |key: &str| {
        let value = document.frontmatter.as_ref()?.get(key)?;
        value.as_str().map(str::to_string)
    };
    if let Some(archetype) = field("type").and_then(|kind| registry.archetype(&kind)) {
        let _ = validate_document(archetype, text);
    }
    let id = field("id").unwrap_or_else(|| "FR-001".to_string());
    let spec = Spec::from_repo(RepoLoad {
        documents: vec![LoadedDocument::from_parsed(
            PathBuf::from("spec/FR-001.md"),
            id,
            None,
            document,
        )],
        diagnostics: Vec::new(),
    });
    let model = registry
        .traceability()
        .expect("the fixture declares a model");
    let graph = bind(&extract_file("a.rs", SourceLanguage::Rust, source), model);
    let report = compute_coverage(&spec, registry, &graph, Path::new("")).expect("computes");

    let live = || {
        report
            .minted_targets
            .iter()
            .filter(|target| !target.retired)
    };
    assert_eq!(
        report.totals.total,
        live().count(),
        "total is not the count"
    );
    let backed = live().filter(|target| target.backed).count();
    assert_eq!(report.totals.backed, backed, "backed is not the count");
    assert!(
        backed == 0 || !graph.verifies.is_empty(),
        "backed without a verifying symbol"
    );

    let must_be_backed = report.unbacked_rows.iter().any(|row| !row.strict_exempt);
    let targets = report.totals.total + report.totals.retired;
    // FR-050-AC-84: rows or inputs the counts leave out also fail a strict run.
    let left_out = !report.unread_documents.is_empty()
        || !report.unread_sources.is_empty()
        || report
            .diagnostics
            .iter()
            .any(|found| match found.reason.as_str() {
                "id-outside-id-column" | "repeated-frontmatter-key" => true,
                "obligation-row-states-nothing" => found.value.is_some(),
                _ => false,
            });
    assert_eq!(
        strict_decision(&report, &[], WaiverPolicy::Reject).is_ok(),
        targets > 0 && !must_be_backed && report.status_lies.is_empty() && !left_out,
        "the strict verdict does not follow from the report"
    );
    assert_eq!(
        compute_coverage(&spec, registry, &graph, Path::new("")).expect("computes"),
        report,
        "coverage is not deterministic"
    );
}

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    let (text, source) = input.split_once("\n%%%%\n").unwrap_or((input, ""));
    support::on_large_stack(|| judge(text, source));
});
