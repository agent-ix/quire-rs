//! Every finding and diagnostic names its condition with a stable `code`.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use quire_rs::grammar::is_severity_key;
use quire_rs::{
    validate_bundle_at, validate_document_in_registry, BundlePosture, BundleReport, Registry,
    ValidationReason,
};

/// An `FR` with a grammar, a failing choice, a record schema that needs
/// `closed_by`, and a semantic block, so one document gives a finding of each
/// source of codes.
const MANIFEST: &str = "\
name: codes
version: 0.1.0
artifact_types:
- name: FR
  grammar_ref: iso-spec-core
  body_extraction:
    yield_pattern:
      match:
        status:
          from: frontmatter_field
          path: [status]
          required: true
          assert:
            choices: [open]
        closed_by:
          from: frontmatter_field
          path: [closed_by]
          required: false
  record_validation:
    schema: schemas/record.json
    locate_absence_at: status
semantic:
  contract_version: 1.0.0
  package: agent-ix/codes
  exports: [FR]
  targets: [json-schema, markdown]
";

const RECORD: &str = r#"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "type": "object",
  "required": ["closed_by"]
}"#;

const DOCUMENT: &str = "\
---
id: FR-001
type: FR
object: Nowhere
status: closed
---

# One

## Description

The pump shall start and shall stop.
";

fn registry() -> Registry {
    let schemas = BTreeMap::from([("schemas/record.json".to_string(), RECORD.to_string())]);
    let registry = Registry::from_inline_parts(MANIFEST.as_bytes(), &schemas).expect("registry");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

#[trace("FR-032-AC-14")]
#[test]
fn every_document_finding_carries_the_code_of_its_condition() {
    let registry = registry();
    let archetype = registry.archetype("FR").expect("FR");
    let result = validate_document_in_registry(&registry, archetype, DOCUMENT);

    let errors: BTreeSet<_> = result
        .errors
        .iter()
        .map(|e| (e.reason.as_str(), e.code.as_ref()))
        .collect();
    assert_eq!(
        errors,
        BTreeSet::from([
            ("assert", "assert"),
            ("semantic", "semantic.record-invalid"),
        ]),
        "{:?}",
        result.errors
    );
    let warnings: BTreeSet<_> = result
        .warnings
        .iter()
        .map(|w| (w.reason.as_str(), w.code.as_ref()))
        .collect();
    assert!(
        warnings.contains(&("grammar", "ears:non-singular")),
        "{warnings:?}"
    );
    assert!(
        warnings.contains(&("unknown-object-type", "unknown-object-type")),
        "{warnings:?}"
    );

    // The message still opens with the code, as it did before the field.
    for error in &result.errors {
        if error.reason == ValidationReason::Semantic {
            assert!(
                error.message.starts_with(&format!("{}: [FR] ", error.code)),
                "{}",
                error.message
            );
        }
    }
    for warning in &result.warnings {
        if warning.reason == ValidationReason::Grammar {
            assert!(is_severity_key(&warning.code), "{}", warning.code);
            assert!(
                warning.message.starts_with(&format!("[{}] ", warning.code)),
                "{}",
                warning.message
            );
        }
    }
}

fn codes(report: &BundleReport) -> BTreeSet<(String, String)> {
    report
        .errors
        .iter()
        .chain(&report.warnings)
        .map(|f| (f.reason.to_string(), f.code.to_string()))
        .collect()
}

#[trace("FR-057-AC-12")]
#[test]
fn every_bundle_finding_carries_the_code_of_its_condition() {
    let bundle = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        bundle.path().join("FR-001.md"),
        format!("{DOCUMENT}\nSee [it](ix://o/r/MISSING).\n"),
    )
    .expect("write");
    std::fs::write(
        bundle.path().join("X-001.md"),
        "---\nid: X-001\ntype: Unheard\n---\n# X\n",
    )
    .expect("write");
    let report = validate_bundle_at(bundle.path(), &registry(), BundlePosture::Strict);

    let found = codes(&report);
    for (reason, code) in [
        ("dangling-reference", "refs:dangling-reference"),
        ("semantic", "semantic.record-invalid"),
        ("grammar", "ears:non-singular"),
        ("assert", "assert"),
        ("unknown-type", "unknown-type"),
    ] {
        assert!(
            found.contains(&(reason.to_string(), code.to_string())),
            "{reason} {code}: {found:?}"
        );
    }
    for finding in report.errors.iter().chain(&report.warnings) {
        if let Some(key) = finding.severity_key() {
            assert_eq!(finding.code, key);
        }
    }
}
