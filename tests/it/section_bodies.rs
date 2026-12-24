//! A `section_body` value is the whole authored section: it ends at the next
//! heading of its own level or above, and its heading lines are
//! not content.

use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::{
    extract, parse_document, validate_document, ExtractionDsl, Registry, ValidationReason,
};
use serde_json::{json, Map, Value};

fn records(dsl: &str, text: &str) -> Vec<Map<String, Value>> {
    let dsl: ExtractionDsl = serde_yaml::from_str(dsl).expect("dsl");
    extract(&parse_document(text), &dsl)
        .expect("extracts")
        .records
}

const PLAN: &str = "yield_pattern:\n  match:\n\
    \x20   assessment: {from: section_body, after_heading: Assessment, required: true}\n\
    \x20   scope: {from: section_body, after_heading: Scope, required: false}\n";

const TRIAGE: &str = "yield_pattern:\n  match:\n\
    \x20   triage: {from: section_body, after_heading: Triage, required: true}\n";

#[trace("FR-011-AC-24")]
#[test]
fn the_filed_section_keeps_its_subsections() {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../fixtures/corpus_cases/plat-2902-section-subsections.json"
    ))
    .expect("cases");
    for case in cases {
        let name = case["name"].as_str().expect("name");
        let text = case["input"]["document"].as_str().expect("document");
        assert_eq!(
            json!(records(PLAN, text)),
            json!([case["expect"]["record"]]),
            "{name}"
        );
    }
}

#[trace("FR-011-AC-24")]
#[test]
fn a_subsection_value_keeps_its_line_endings_and_ends_with_its_own_level() {
    let body = "## Assessment\n\nOn arrival.\n\n### Triage\n\nOne day.\n\n#### Notes\n\nAlways.";
    let text = format!("\u{feff}---\nid: PLN-001\n---\n{body}").replace('\n', "\r\n");
    assert_eq!(
        records(PLAN, &text)[0]["assessment"],
        "On arrival.\r\n\r\n### Triage\r\n\r\nOne day.\r\n\r\n#### Notes\r\n\r\nAlways."
    );
    assert_eq!(
        records(TRIAGE, &text)[0]["triage"],
        "One day.\r\n\r\n#### Notes\r\n\r\nAlways."
    );
}

#[trace("FR-011-AC-24")]
#[test]
fn an_iteration_unit_reads_its_own_subsections_only() {
    let text = "# Plan\n\n## Phases\n\n\
         ### One\n\n#### Detail\n\nfirst\n\n##### More\n\nmore\n\n\
         ### Two\n\n#### Detail\n\nsecond\n";
    let found = records(
        "yield_pattern:\n  iterate_over: {kind: heading, section_path: [Plan, Phases], depth: 1}\n\
         \x20 per_match:\n    detail: {from: section_body, after_heading: Detail}\n",
        text,
    );
    let details: Vec<&Value> = found.iter().map(|record| &record["detail"]).collect();
    assert_eq!(details, ["first\n\n##### More\n\nmore", "second"]);
    let contents: Vec<&Value> = found.iter().map(|record| &record["content"]).collect();
    assert_eq!(
        contents,
        [
            "#### Detail\n\nfirst\n\n##### More\n\nmore",
            "#### Detail\n\nsecond"
        ]
    );
}

/// The module whose `plan` requires an `Assessment` section.
fn plan_module(root: &Path) -> Registry {
    fs::write(
        root.join("manifest.yaml"),
        "name: section-bodies\nversion: 0.1.0\nartifact_types:\n- name: plan\n\
         \x20 data_schema: {type: object}\n  body_extraction:\n    yield_pattern:\n      match:\n\
         \x20       assessment: {from: section_body, after_heading: Assessment, required: true}\n",
    )
    .expect("write");
    let registry = Registry::load_module(root).expect("module loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

#[trace("FR-032-AC-15")]
#[test]
fn heading_lines_alone_do_not_fill_a_required_section() {
    let dir = tempfile::tempdir().expect("tempdir");
    let registry = plan_module(dir.path());
    let plan = registry.archetype("plan").expect("plan");

    for (section, expected) in [
        ("### Triage\n\nWithin one day.\n", None),
        ("### Triage\n", Some(ValidationReason::Empty)),
        ("### Triage\n\n#### Notes\n", Some(ValidationReason::Empty)),
        ("### Triage\n\nTODO\n", Some(ValidationReason::Placeholder)),
        (
            "{{assessment}}\n\n### Triage\n\n{{triage}}\n",
            Some(ValidationReason::Placeholder),
        ),
        (
            "TBD\n\n### Triage\n\nWithin one day.\n",
            Some(ValidationReason::Placeholder),
        ),
    ] {
        let text = format!("---\nid: PLN-001\ntype: plan\n---\n\n## Assessment\n\n{section}");
        let found: Vec<ValidationReason> = validate_document(plan, &text)
            .errors
            .iter()
            .map(|error| error.reason)
            .collect();
        assert_eq!(found, Vec::from_iter(expected), "{section:?}");
    }
}

#[trace("FR-011-AC-17", "FR-032-AC-7")]
#[test]
fn a_value_that_starts_and_ends_with_a_marker_keeps_the_text_between_them() {
    let dir = tempfile::tempdir().expect("tempdir");
    let registry = plan_module(dir.path());
    let plan = registry.archetype("plan").expect("plan");
    for (section, kept) in [
        (
            "{{owner}} decides.\n\n### Templates\n\nEvery form ends with {{notice}}",
            true,
        ),
        ("{{owner}} decides, then {{deputy}}", true),
        ("{{assessment}}", false),
        ("{{owner}}\n\n{{deputy}}", false),
    ] {
        let text = format!("---\nid: PLN-001\ntype: plan\n---\n\n## Assessment\n\n{section}\n");
        let found = records(
            "yield_pattern:\n  match:\n    id: {from: frontmatter_field, path: [id]}\n\
             \x20   assessment: {from: section_body, after_heading: Assessment, required: false}\n",
            &text,
        );
        assert_eq!(
            found[0].get("assessment"),
            kept.then(|| json!(section)).as_ref(),
            "{section:?}"
        );
        let reasons: Vec<ValidationReason> = validate_document(plan, &text)
            .errors
            .iter()
            .map(|error| error.reason)
            .collect();
        let expected = (!kept).then_some(ValidationReason::Placeholder);
        assert_eq!(reasons, Vec::from_iter(expected), "{section:?}");
    }
}
