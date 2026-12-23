//! Every table of a section is read, by every reader (FR-010-AC-12), and a
//! criterion that no reader can take is named with its line.

use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::coverage::{compute, CoverageReport};
use quire_rs::evidence::{strict_decision, WaiverPolicy};
use quire_rs::obligation::inventory::InventoryCauseCode;
use quire_rs::symbols::{extract_tree, trace};
use quire_rs::{
    classify_document_criteria, extract, glossary_terms, lint_document, parse_document,
    validate_bundle_at, validate_document, BundlePosture, ExtractionDsl, LintRule, Registry, Spec,
};
use serde_json::{json, Value};

const MODULE: &str = "\
name: section-tables
version: 0.1.0
artifact_types:
- name: FR
  grammar_ref: iso-spec-core
  data_schema: {type: object}
  body_extraction:
    yield_pattern:
      match:
        criteria:
          from: table_row
          under_section: Acceptance Criteria
          required: true
          assert:
            columns: [ID, Criteria]
            id_column: ID
            id_pattern: '^FR-001-AC-\\d+$'
- name: Terms
traceability:
  trace_targets:
  - name: acceptance-criterion
    archetype: FR
    section: Acceptance Criteria
    id_column: ID
  document_references: []
  obligations:
  - name: acceptance-criterion
    target: acceptance-criterion
    statement_column: Criteria
";

const HEAD: &str = "---\nid: FR-001\ntype: FR\ntitle: Pitch\n---\n\n# Pitch\n\n";

/// A criteria table with one row for each number.
fn criteria(numbers: &[u32]) -> String {
    let mut table = String::from("| ID | Criteria |\n|----|----------|\n");
    for n in numbers {
        table.push_str(&format!(
            "| FR-001-AC-{n} | The pitch angle is limited to {n} degrees. |\n"
        ));
    }
    table
}

/// A document whose section `heading` holds `second` after a table `first` in
/// each arrangement that belongs to the section.
fn arrangements(heading: &str, first: &str, second: &str) -> [(&'static str, String); 3] {
    [
        (
            "after a sentence",
            format!("{HEAD}## {heading}\n\n{first}\nIn storm mode also:\n\n{second}"),
        ),
        (
            "under a deeper heading",
            format!("{HEAD}## {heading}\n\n{first}\n### Storm mode\n\n{second}"),
        ),
        (
            "in a second section with the heading",
            format!("{HEAD}## {heading}\n\n{first}\n## Notes\n\nx\n\n## {heading}\n\n{second}"),
        ),
    ]
}

/// The 1-based line of `text` that contains `needle`.
fn line_of(text: &str, needle: &str) -> usize {
    1 + text
        .lines()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("`{needle}` is in the text"))
}

fn registry(root: &Path) -> Registry {
    fs::create_dir_all(root.join("module")).expect("mkdir");
    fs::write(root.join("module/manifest.yaml"), MODULE).expect("write");
    let registry = Registry::load_module(&root.join("module")).expect("module loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

/// The bundle with `text` as its one FR.
struct Bundle {
    dir: tempfile::TempDir,
    registry: Registry,
}

impl Bundle {
    fn new(text: &str) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let registry = registry(dir.path());
        fs::create_dir_all(dir.path().join("spec")).expect("mkdir");
        fs::write(dir.path().join("spec/FR-001.md"), text).expect("write");
        Self { dir, registry }
    }

    fn coverage(&self) -> CoverageReport {
        let scope = self.dir.path().join("spec");
        let source = self.dir.path().join("src");
        fs::create_dir_all(&source).expect("mkdir");
        let model = self.registry.traceability().expect("model");
        let graph = trace::bind(&extract_tree(&source), model);
        compute(&Spec::from_path(&scope), &self.registry, &graph, &scope).expect("coverage")
    }
}

/// `(value, line)` of each diagnostic with `reason`.
fn diagnostics(report: &CoverageReport, reason: &str) -> Vec<(String, usize)> {
    report
        .diagnostics
        .iter()
        .filter(|found| found.reason == reason)
        .map(|found| {
            (
                found.value.clone().unwrap_or_default(),
                found.line.unwrap_or_default(),
            )
        })
        .collect()
}

fn strict_causes(report: &CoverageReport) -> String {
    match strict_decision(report, &[], WaiverPolicy::Reject) {
        Ok(_) => String::new(),
        Err(rejected) => format!("{rejected:?}"),
    }
}

/// No row is named as unread. A section in which no table has a declared column
/// is still named as such.
fn assert_nothing_is_unread(report: &CoverageReport, what: &str) {
    for reason in ["id-outside-id-column", "obligation-row-states-nothing"] {
        let named = diagnostics(report, reason);
        assert!(
            named.iter().all(|(value, _)| value.is_empty()),
            "{what}: {named:?}"
        );
    }
    assert!(!strict_causes(report).contains("UnreadRows"), "{what}");
}

/// `(id, line, statement, property, first signal)` of each criterion record.
fn records(text: &str) -> Vec<(String, usize, String, &'static str, Option<&'static str>)> {
    let dir = tempfile::tempdir().expect("tempdir");
    let registry = registry(dir.path());
    let archetype = registry.archetype("FR").expect("FR");
    classify_document_criteria(&registry, archetype, text, None)
        .into_iter()
        .map(|record| {
            (
                record.row_id.unwrap_or_default(),
                record.line.unwrap_or_default(),
                record.statement,
                record.property.as_str(),
                record.signals.first().copied(),
            )
        })
        .collect()
}

#[trace("FR-049-AC-33", "FR-049-AC-29")]
#[test]
fn coverage_counts_the_criteria_of_every_table_of_the_section() {
    let one = Bundle::new(&format!(
        "{HEAD}## Acceptance Criteria\n\n{}",
        criteria(&[1, 2])
    ));
    let expected = ["FR-001-AC-1", "FR-001-AC-2"];
    let ids = |report: &CoverageReport| -> Vec<String> {
        report.minted_targets.iter().map(|t| t.id.clone()).collect()
    };
    assert_eq!(ids(&one.coverage()), expected, "one table");
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), &criteria(&[2])) {
        let report = Bundle::new(&text).coverage();
        assert_eq!(ids(&report), expected, "{what}");
        assert_eq!(
            report.minted_targets[1].line,
            line_of(&text, "AC-2"),
            "{what}"
        );
        assert_eq!(report.obligations.len(), 2, "{what}");
        assert!(
            report.diagnostics.is_empty(),
            "{what}: {:#?}",
            report.diagnostics
        );
    }
}

#[trace("FR-049-AC-33")]
#[test]
fn a_section_with_its_only_table_under_a_deeper_heading_holds_a_table() {
    let text = format!(
        "{HEAD}## Acceptance Criteria\n\n### Normal\n\n{}",
        criteria(&[1])
    );
    let report = Bundle::new(&text).coverage();
    assert_eq!(report.minted_targets.len(), 1);
    assert!(
        diagnostics(&report, "section-holds-no-table").is_empty(),
        "{:#?}",
        report.diagnostics
    );
}

#[trace("FR-049-AC-33", "FR-010-AC-12")]
#[test]
fn a_fenced_table_and_a_table_of_the_next_section_are_no_criteria() {
    let text = format!(
        "{HEAD}## Acceptance Criteria\n\n{}\n```\n{}```\n\n## Notes\n\n{}",
        criteria(&[1]),
        criteria(&[2]),
        criteria(&[3])
    );
    let report = Bundle::new(&text).coverage();
    assert_eq!(report.minted_targets.len(), 1);
    assert_eq!(records(&text).len(), 1);
}

#[trace("FR-049-AC-34", "FR-050-AC-84", "FR-049-AC-35")]
#[test]
fn a_criterion_in_a_table_with_another_header_is_named_and_fails_strict() {
    let other = "| Case | Criteria |\n|------|----------|\n\
                 | FR-001-AC-2 | The rotor stops within 20 seconds. |\n";
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), other) {
        let report = Bundle::new(&text).coverage();
        assert_eq!(
            diagnostics(&report, "id-outside-id-column"),
            [("FR-001-AC-2".to_string(), line_of(&text, "AC-2"))],
            "{what}"
        );
        assert!(strict_causes(&report).contains("UnreadRows"), "{what}");
    }
    // A table that only names criteria which are read is a legend.
    let legend = "| Case | Test |\n|------|------|\n| FR-001-AC-1 | bench |\n| x | y |\n";
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), legend) {
        assert_nothing_is_unread(&Bundle::new(&text).coverage(), what);
    }
}

#[trace("FR-049-AC-35", "FR-050-AC-84")]
#[test]
fn an_id_in_a_table_without_the_statement_column_is_a_row_that_states_nothing() {
    let other = "| ID | Requirement |\n|----|-------------|\n\
                 | FR-001-AC-2 | The rotor stops within 20 seconds. |\n";
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), other) {
        let bundle = Bundle::new(&text);
        let report = bundle.coverage();
        let line = line_of(&text, "AC-2");
        assert_eq!(
            diagnostics(&report, "obligation-row-states-nothing"),
            [("FR-001-AC-2".to_string(), line)],
            "{what}"
        );
        assert!(strict_causes(&report).contains("UnreadRows"), "{what}");
        let inventory = quire_rs::obligation::inventory(
            &bundle.dir.path().join("spec"),
            bundle.registry.traceability().expect("model"),
            &["acceptance-criterion"],
            Default::default(),
        );
        let causes: Vec<_> = inventory
            .causes()
            .iter()
            .map(|cause| (cause.code(), cause.line()))
            .collect();
        // In a section where no table has both columns the cause is the table.
        let expected = match what {
            "in a second section with the heading" => {
                (InventoryCauseCode::MissingColumn, Some(line - 2))
            }
            _ => (InventoryCauseCode::UnusableRow, Some(line)),
        };
        assert_eq!(causes, [expected], "{what}");
    }
    let listing = "| ID | Test |\n|----|------|\n| FR-001-AC-1 | bench |\n";
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), listing) {
        assert_nothing_is_unread(&Bundle::new(&text).coverage(), what);
    }
}

#[trace("FR-047-AC-20", "FR-052-AC-21")]
#[test]
fn properties_hold_the_criteria_of_every_table() {
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), &criteria(&[2, 3])) {
        let found: Vec<_> = records(&text)
            .into_iter()
            .map(|(id, line, ..)| (id, line))
            .collect();
        let expected: Vec<_> = ["FR-001-AC-1", "FR-001-AC-2", "FR-001-AC-3"]
            .map(|id| (id.to_string(), line_of(&text, id)))
            .into();
        assert_eq!(found, expected, "{what}");
    }
}

#[trace("FR-047-AC-21", "FR-052-AC-21")]
#[test]
fn a_criterion_without_readable_text_has_a_record_and_a_finding() {
    let other = "| ID | Requirement |\n|----|-------------|\n\
                 | FR-001-AC-2 | The rotor stops within 20 seconds. |\n";
    let blank = "| ID | Criteria |\n|----|----------|\n| FR-001-AC-2 | |\n";
    for second in [other, blank] {
        for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), second) {
            let found = records(&text);
            assert_eq!(found.len(), 2, "{what}: {found:?}");
            assert_eq!(
                found[1],
                (
                    "FR-001-AC-2".to_string(),
                    line_of(&text, "AC-2"),
                    String::new(),
                    "unclassified",
                    Some("criterion:no-statement")
                ),
                "{what}"
            );
            assert_eq!(
                grammar_lines(&text, "unread-criterion"),
                [line_of(&text, "AC-2")],
                "{what}"
            );
        }
    }
    let listing = "| ID | Test |\n|----|------|\n| FR-001-AC-1 | bench |\n";
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), listing) {
        assert_eq!(records(&text).len(), 1, "{what}");
        assert!(
            grammar_lines(&text, "unread-criterion").is_empty(),
            "{what}"
        );
    }
}

/// The lines of the grammar findings of `text` whose message or key names `check`.
fn grammar_lines(text: &str, check: &str) -> Vec<usize> {
    let doc = parse_document(text);
    let vocabularies = quire_rs::grammar::GrammarVocabularies::defaults();
    let offset = text
        .lines()
        .skip(1)
        .position(|line| line == "---")
        .expect("frontmatter")
        + 2;
    quire_rs::check_document_grammar("iso-spec-core", "FR", &doc, offset, vocabularies)
        .into_iter()
        .filter(|finding| finding.check == check)
        .map(|finding| finding.line.expect("a line"))
        .collect()
}

#[trace("FR-042-AC-11", "FR-056-AC-14")]
#[test]
fn requirement_statements_of_every_table_and_section_are_checked() {
    let table = |id: &str, text: &str| {
        format!("| ID | Constraint |\n|----|------------|\n| {id} | {text} |\n")
    };
    let good = table("FR-001-CON-1", "The controller shall log each stop.");
    let bad = table(
        "FR-001-CON-2",
        "The controller shall handle the stop as appropriate.",
    );
    let control = format!("{HEAD}## Constraints\n\n{bad}");
    let checks = ["vague-response", "ambiguous-term"];
    let checks: Vec<&str> = checks
        .into_iter()
        .filter(|check| !grammar_lines(&control, check).is_empty())
        .collect();
    assert!(!checks.is_empty(), "the control has a finding");
    for (what, text) in arrangements("Constraints", &good, &bad) {
        for check in &checks {
            assert_eq!(
                grammar_lines(&text, check),
                [line_of(&text, "CON-2")],
                "{what}: {check}"
            );
        }
    }
}

/// `(reason, line)` of each validation error of `text` as an FR.
fn errors(text: &str) -> Vec<(&'static str, usize, String)> {
    let dir = tempfile::tempdir().expect("tempdir");
    let registry = registry(dir.path());
    validate_document(registry.archetype("FR").expect("FR"), text)
        .errors
        .into_iter()
        // Every reader reads such a document all the same.
        .filter(|e| e.reason.as_str() != "duplicate-heading")
        .map(|e| (e.reason.as_str(), e.line.unwrap_or_default(), e.message))
        .collect()
}

#[trace("FR-033-AC-23")]
#[test]
fn a_wrong_id_in_a_later_table_fails_at_its_own_line() {
    let wrong = "| ID | Criteria |\n|----|----------|\n| AC-two | The rotor stops. |\n";
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), wrong) {
        let found = errors(&text);
        assert_eq!(found.len(), 1, "{what}: {found:?}");
        assert_eq!(found[0].1, line_of(&text, "AC-two"), "{what}");
        assert!(found[0].2.contains("AC-two"), "{what}: {found:?}");
    }
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), &criteria(&[2])) {
        assert!(errors(&text).is_empty(), "{what}: {:?}", errors(&text));
    }
}

#[trace("FR-033-AC-24")]
#[test]
fn a_later_table_with_a_criterion_that_no_locator_reads_is_an_error() {
    let other = "| ID | Requirement |\n|----|-------------|\n\
                 | FR-001-AC-1 | a |\n| FR-001-AC-2 | b |\n";
    for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), other) {
        let found = errors(&text);
        assert_eq!(found.len(), 1, "{what}: {found:?}");
        assert_eq!(found[0].1, line_of(&text, "AC-2"), "{what}");
        assert!(found[0].2.contains("FR-001-AC-2"), "{what}: {found:?}");
    }
    let listing = "| ID | Test |\n|----|------|\n| FR-001-AC-1 | bench |\n";
    let legend = "| Term | Meaning |\n|------|---------|\n| x | y |\n";
    for second in [listing, legend] {
        for (what, text) in arrangements("Acceptance Criteria", &criteria(&[1]), second) {
            assert!(errors(&text).is_empty(), "{what}: {:?}", errors(&text));
        }
    }
}

#[trace("FR-011-AC-23", "FR-010-AC-12")]
#[test]
fn extraction_yields_the_rows_of_every_selected_table() {
    let dsl: ExtractionDsl = serde_yaml::from_str(
        "yield_pattern:\n  match:\n\
         \x20   ids:\n      from: table_row\n      under_section: Limits\n      column: ID\n      multiple: true\n\
         \x20     assert: {columns: [ID, Value]}\n\
         \x20   names:\n      from: table_row\n      under_section: Limits\n      column: Name\n      multiple: true\n\
         \x20     assert: {columns: [Name, Unit]}\n",
    )
    .expect("dsl");
    let table = |id: &str| format!("| ID | Value |\n|----|-------|\n| {id} | 1 |\n");
    let units = "\n| Name | Unit |\n|------|------|\n| pitch | deg |\n";
    for (what, text) in arrangements("Limits", &format!("{}{units}", table("L-1")), &table("L-2")) {
        let result = extract(&parse_document(&text), &dsl).expect("extracts");
        let found = serde_json::to_string(&result.records).expect("json");
        for value in ["L-1", "L-2", "pitch"] {
            assert!(found.contains(value), "{what}: no `{value}` in {found}");
        }
    }
}

#[trace("FR-011-AC-23")]
#[test]
fn iteration_gives_a_unit_for_each_row_of_every_table() {
    let dsl: ExtractionDsl = serde_yaml::from_str(
        "yield_pattern:\n  iterate_over: {kind: table_row, section_path: [Pitch, Limits]}\n\
         \x20 per_match:\n    note: {from: section_body, after_heading: Notes, required: false}\n",
    )
    .expect("dsl");
    let table = |id: &str| format!("| ID | Value |\n|----|-------|\n| {id} | 1 |\n");
    for (what, text) in arrangements("Limits", &table("L-1"), &table("L-2")) {
        let result = extract(&parse_document(&text), &dsl).expect("extracts");
        let found = serde_json::to_string(&result.records).expect("json");
        assert!(
            found.contains("L-1") && found.contains("L-2"),
            "{what}: {found}"
        );
    }
}

#[trace("FR-036-AC-8")]
#[test]
fn a_table_column_rule_checks_every_table() {
    let rules: Vec<LintRule> = serde_yaml::from_str(
        "- {type: table_column_values, id: method, section: Checks, column: Method, allowed: [Test]}",
    )
    .expect("rules");
    let table = |value: &str| format!("| ID | Method |\n|----|--------|\n| a | {value} |\n");
    for (what, text) in arrangements("Checks", &table("Test"), &table("Hope")) {
        let found = lint_document(&rules, Some("FR"), &parse_document(&text));
        assert_eq!(found.len(), 1, "{what}: {found:?}");
        assert!(found[0].message.contains("table 2"), "{what}: {found:?}");
        assert!(found[0].message.contains("Hope"), "{what}: {found:?}");
    }
    let other = "| Term | Meaning |\n|------|---------|\n| x | y |\n";
    for (what, text) in arrangements("Checks", &table("Test"), other) {
        let found = lint_document(&rules, Some("FR"), &parse_document(&text));
        assert!(found.is_empty(), "{what}: {found:?}");
    }
}

#[trace("FR-044-AC-9")]
#[test]
fn the_glossary_holds_the_terms_of_every_table() {
    let table =
        |term: &str| format!("| Term | Definition |\n|------|------------|\n| {term} | x |\n");
    for heading in ["Terms", "Ubiquitous Language"] {
        for (what, text) in arrangements(heading, &table("Nacelle"), &table("Yaw drive")) {
            let dir = tempfile::tempdir().expect("tempdir");
            fs::write(dir.path().join("terms.md"), &text).expect("write");
            let terms = glossary_terms(&Spec::from_path(dir.path()));
            for term in ["Nacelle", "Yaw drive"] {
                assert!(
                    terms.iter().any(|t| t.eq_ignore_ascii_case(term)),
                    "{heading}, {what}: {terms:?}"
                );
            }
        }
    }
}

#[trace("FR-049-AC-34")]
#[test]
fn the_bundle_report_names_a_criterion_outside_the_id_column() {
    let other = "| Case | Criteria |\n|------|----------|\n\
                 | FR-001-AC-2 | The rotor stops within 20 seconds. |\n";
    let text = format!(
        "{HEAD}## Acceptance Criteria\n\n{}\nAlso:\n\n{other}",
        criteria(&[1])
    );
    let bundle = Bundle::new(&text);
    let manifest = MODULE.replace(
        "  document_references: []\n",
        "  document_references:\n  - {name: v, archetype: FR, section: Acceptance Criteria, \
         column: Criteria, pattern: '(FR-\\d+-AC-\\d+)', targets: [acceptance-criterion]}\n",
    );
    fs::write(bundle.dir.path().join("module/manifest.yaml"), manifest).expect("write");
    let registry = Registry::load_module(&bundle.dir.path().join("module")).expect("module");
    for posture in [BundlePosture::Strict, BundlePosture::Okf] {
        let report = validate_bundle_at(&bundle.dir.path().join("spec"), &registry, posture);
        let found: Vec<Value> = report
            .warnings
            .iter()
            .filter(|w| w.reason == "id-outside-id-column")
            .map(|w| json!([w.pack, w.line]))
            .collect();
        assert_eq!(
            found,
            [json!(["trace", line_of(&text, "AC-2")])],
            "{posture:?}: {:#?}",
            report.warnings
        );
    }
}

/// The declarative cases of both defects, each with its control.
#[trace("FR-049-AC-29", "FR-049-AC-34", "FR-050-AC-83")]
#[test]
fn the_filed_documents_give_every_criterion_or_name_what_is_left_out() {
    for fixture in [
        include_str!("../fixtures/corpus_cases/plat-2873-second-criteria-table.json"),
        include_str!("../fixtures/corpus_cases/plat-2901-repeated-frontmatter-key.json"),
    ] {
        let cases: Vec<Value> = serde_json::from_str(fixture).expect("cases");
        for case in cases {
            let name = case["name"].as_str().expect("name");
            let text = case["input"]["document"].as_str().expect("document");
            let report = Bundle::new(text).coverage();
            let criteria: Vec<Value> = report
                .minted_targets
                .iter()
                .map(|target| json!([target.id, target.line]))
                .collect();
            assert_eq!(json!(criteria), case["expect"]["criteria"], "{name}");
            let found: Vec<Value> = report
                .diagnostics
                .iter()
                .map(|found| json!([found.reason, found.value, found.line]))
                .collect();
            assert_eq!(json!(found), case["expect"]["diagnostics"], "{name}");
            for reason in case["expect"]["absent_diagnostic_reasons"]
                .as_array()
                .expect("reasons")
            {
                assert!(found.iter().all(|f| &f[0] != reason), "{name}: {reason}");
            }
        }
    }
}

#[trace("FR-047-AC-21", "FR-049-AC-34", "FR-052-AC-21")]
#[test]
fn a_criterion_row_outside_every_table_is_named() {
    let row = "| FR-001-AC-2 | The rotor stops within 20 seconds. |\n";
    for (what, between) in [
        ("after a blank line", "\n"),
        ("after a sentence", "In storm mode also:\n"),
        ("after a comment", "<!-- storm mode -->\n"),
    ] {
        let text = format!(
            "{HEAD}## Acceptance Criteria\n\n{}{between}{row}",
            criteria(&[1])
        );
        let line = line_of(&text, "AC-2");
        let report = Bundle::new(&text).coverage();
        assert_eq!(
            diagnostics(&report, "id-outside-id-column"),
            [("FR-001-AC-2".to_string(), line)],
            "{what}"
        );
        assert!(strict_causes(&report).contains("UnreadRows"), "{what}");
        let found = records(&text);
        assert_eq!(found.len(), 2, "{what}: {found:?}");
        assert_eq!(found[1].0, "FR-001-AC-2", "{what}");
        assert_eq!(grammar_lines(&text, "unread-criterion"), [line], "{what}");
    }
    // A row in a comment or a fence is no criterion of the document.
    for between in [format!("\n<!--\n{row}-->\n"), format!("\n```\n{row}```\n")] {
        let text = format!(
            "{HEAD}## Acceptance Criteria\n\n{}{between}",
            criteria(&[1])
        );
        assert_nothing_is_unread(&Bundle::new(&text).coverage(), &between);
        assert!(grammar_lines(&text, "unread-criterion").is_empty());
    }
}

#[trace("FR-047-AC-21", "FR-052-AC-21")]
#[test]
fn a_bold_or_code_marked_id_without_text_is_named() {
    for id in ["**FR-001-AC-2**", "`FR-001-AC-2`", "_AC-2_"] {
        let text = format!(
            "{HEAD}## Acceptance Criteria\n\n{}\nAlso:\n\n| ID | Criterion |\n|----|----|\n\
             | {id} | The rotor stops within 20 seconds. |\n",
            criteria(&[1])
        );
        let line = line_of(&text, "AC-2");
        let found = records(&text);
        assert_eq!(found.len(), 2, "{id}: {found:?}");
        assert!(found[1].0.ends_with("AC-2") && !found[1].0.contains(['*', '`', '_']));
        assert_eq!(grammar_lines(&text, "unread-criterion"), [line], "{id}");
    }
}

/// The criterion `AC-2` in a place that no table reader takes, after a table
/// that gives `AC-1`, is named by line in coverage, properties and the grammar.
fn assert_second_criterion_is_named(rest: &str, id: &str) {
    let text = format!("{HEAD}## Acceptance Criteria\n\n{}\n{rest}", criteria(&[1]));
    let line = line_of(&text, "AC-2");
    let report = Bundle::new(&text).coverage();
    assert_eq!(
        diagnostics(&report, "id-outside-id-column"),
        [(id.to_string(), line)],
        "{rest}"
    );
    let found = records(&text);
    assert_eq!(found.len(), 2, "{rest}: {found:?}");
    assert_eq!((found[1].0.as_str(), found[1].1), (id, line), "{rest}");
    assert_eq!(grammar_lines(&text, "unread-criterion"), [line], "{rest}");
}

/// A table without the id column that names `cell`.
fn without_id_column(cell: &str) -> String {
    format!("| Id no. | Text |\n|----|----|\n| {cell} | The rotor stops. |\n")
}

#[trace("FR-047-AC-21", "FR-049-AC-34")]
#[test]
fn a_short_id_in_a_table_without_an_id_column_is_named() {
    assert_second_criterion_is_named(&without_id_column("AC-2"), "AC-2");
}

#[trace("FR-047-AC-21", "FR-049-AC-34")]
#[test]
fn a_linked_id_in_a_table_without_an_id_column_is_named() {
    assert_second_criterion_is_named(&without_id_column("[FR-001-AC-2](#x)"), "FR-001-AC-2");
}

#[trace("FR-047-AC-21", "FR-049-AC-34")]
#[test]
fn a_row_without_outer_pipes_after_a_blank_line_is_named() {
    assert_second_criterion_is_named("FR-001-AC-2 | The rotor stops. | Test\n", "FR-001-AC-2");
}

#[trace("FR-047-AC-21", "FR-049-AC-34")]
#[test]
fn a_mention_of_a_criterion_that_is_read_is_silent_in_every_form() {
    for rest in [
        without_id_column("AC-1"),
        without_id_column("[AC-1](#x)"),
        without_id_column("[FR-001-AC-1](#x)"),
        without_id_column("UTF-8"),
        "AC-1 | The rotor stops. | Test\n".to_string(),
        "FR-001-AC-1 | The rotor stops. | Test\n".to_string(),
        "Set the pitch with a | b, as AC-2 says.\n".to_string(),
    ] {
        let text = format!("{HEAD}## Acceptance Criteria\n\n{}\n{rest}", criteria(&[1]));
        assert_nothing_is_unread(&Bundle::new(&text).coverage(), &rest);
        assert!(
            grammar_lines(&text, "unread-criterion").is_empty(),
            "{rest}"
        );
    }
}
