//! Sections of a record that hold data nothing reads (FR-104).

use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::grammar::{GrammarSeverity, GrammarSeverityLevel};
use quire_rs::{validate_bundle_at, BundleFinding, BundlePosture, Registry};
use serde_json::json;
use tempfile::TempDir;

/// Two types: `ledger` reads sections by locator, by record key and by a trace
/// target; `note` has no record schema.
const MANIFEST: &str = r#"manifest_version: 1.0.0
name: acme-books
version: 0.1.0
object_types:
- name: ledger
  body_extraction:
    yield_pattern:
      match:
        opening:
          from: table_row
          under_section: Opening Balances
          required: false
  data_schema:
    schema: schemas/Ledger.json
- name: note
semantic:
  contract_version: 1.0.0
  package: acme/books
  exports: [ledger, note]
  mappings: [MAPPINGS]
  targets: [json-schema, markdown]
traceability:
  trace_targets:
  - name: check
    archetype: ledger
    section: Checks
    id_column: ID
    required: false
"#;

const TABLE: &str = "| ID | Amount |\n|---|---|\n| C-1 | 10 |\n";

fn registry(at: &Path, mappings: &str) -> Registry {
    let module = at.join("module");
    fs::create_dir_all(module.join("schemas")).unwrap();
    fs::write(
        module.join("manifest.yaml"),
        MANIFEST.replace("MAPPINGS", mappings),
    )
    .unwrap();
    let row = json!({
        "type": "object",
        "properties": { "id": { "type": "string" }, "amount": { "type": "integer" } }
    });
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://schemas.agent-ix.org/acme/books/0.1.0/Ledger.json",
        "type": "object",
        "properties": {
            "currency": { "type": "string" },
            "closing_balances": { "type": "array", "items": row }
        }
    });
    fs::write(module.join("schemas/Ledger.json"), schema.to_string()).unwrap();
    Registry::load_module(&module).expect("module")
}

/// The unread-section findings of one document, errors first.
fn findings(
    registry: &Registry,
    posture: BundlePosture,
    ty: &str,
    body: &str,
) -> Vec<BundleFinding> {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("doc.md"),
        format!("---\nid: L-1\ntitle: Main\ntype: {ty}\nobject: {ty}\n---\n# Main\n\n{body}"),
    )
    .unwrap();
    let report = validate_bundle_at(tmp.path(), registry, posture);
    report
        .errors
        .into_iter()
        .chain(report.warnings)
        .filter(|finding| finding.reason == "unread-section")
        .collect()
}

fn okf(ty: &str, body: &str) -> Vec<BundleFinding> {
    let tmp = TempDir::new().unwrap();
    let registry = registry(tmp.path(), "typed-table, record-sections");
    findings(&registry, BundlePosture::Okf, ty, body)
}

#[trace("FR-104-AC-1")]
#[test]
fn a_table_and_a_lone_value_that_no_key_names_are_reported_where_they_are() {
    let body = format!(
        "## Currency\n\n`EUR`\n\n## Closing Balance\n\n{TABLE}\n## Reviewed On\n\n`2026-12-01`\n"
    );
    let found = okf("ledger", &body);
    let seen: Vec<_> = found
        .iter()
        .map(|f| (f.pack, f.severity, f.line, f.message.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (
                Some("sections"),
                GrammarSeverity::Warning,
                Some(13),
                "section 'Closing Balance' holds a table that type 'ledger' does not read, so it \
                 is in no record"
            ),
            (
                Some("sections"),
                GrammarSeverity::Warning,
                Some(19),
                "section 'Reviewed On' holds a value that type 'ledger' does not read, so it is \
                 in no record"
            ),
        ]
    );
}

#[trace("FR-104-AC-2")]
#[test]
fn a_section_that_a_declaration_reads_is_not_reported() {
    for heading in [
        "Closing Balances",
        "closing-balances",
        "Opening Balances",
        "Checks",
        "Properties",
        "Relationships",
        "Invariants",
        "Operations",
    ] {
        let found = okf("ledger", &format!("## {heading}\n\n{TABLE}"));
        assert_eq!(found, [], "{heading}");
    }
    // A reader that names a heading below the section reads the section.
    let below = okf(
        "ledger",
        &format!("## Year end\n\n### Opening Balances\n\n{TABLE}"),
    );
    assert_eq!(below, []);
}

#[trace("FR-104-AC-3")]
#[test]
fn prose_is_not_reported() {
    for prose in [
        "Closed by hand.\n",
        "- one\n- two\n",
        "Paid in `EUR` since May.\n",
        "```sql\nSELECT 1;\n```\n",
        "| ID | Amount |\n|---|---|\n",
        "<!-- | ID |\n|---|\n| C-1 | -->\n",
        "```\n| ID |\n|---|\n| C-1 |\n```\n",
    ] {
        assert_eq!(
            okf("ledger", &format!("## Notes\n\n{prose}")),
            [],
            "{prose}"
        );
    }
}

#[trace("FR-104-AC-4")]
#[test]
fn a_type_that_reads_no_section_into_a_record_key_is_not_checked() {
    let body = format!("## Closing Balance\n\n{TABLE}");
    assert_eq!(okf("note", &body), []);

    let tmp = TempDir::new().unwrap();
    let without_token = registry(tmp.path(), "typed-table");
    assert_eq!(
        findings(&without_token, BundlePosture::Okf, "ledger", &body),
        []
    );
}

#[trace("FR-104-AC-5")]
#[test]
fn the_registry_sets_the_severity_in_both_postures() {
    let tmp = TempDir::new().unwrap();
    let declared = registry(tmp.path(), "typed-table, record-sections");
    let body = format!("## Closing Balance\n\n{TABLE}");
    for posture in [BundlePosture::Okf, BundlePosture::Strict] {
        let severities = |level: Option<GrammarSeverityLevel>| -> Vec<GrammarSeverity> {
            let mut map = declared.grammar_severity().clone();
            if let Some(level) = level {
                map.insert("sections:unread-section".to_string(), level);
            }
            let registry = declared.with_grammar_severity(map);
            findings(&registry, posture, "ledger", &body)
                .iter()
                .map(|finding| finding.severity)
                .collect()
        };
        assert_eq!(severities(None), [GrammarSeverity::Warning]);
        assert_eq!(
            severities(Some(GrammarSeverityLevel::Error)),
            [GrammarSeverity::Error]
        );
        assert_eq!(severities(Some(GrammarSeverityLevel::Off)), []);
    }
}
