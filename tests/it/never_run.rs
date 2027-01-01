//! FR-050-AC-88 to 91, FR-051-AC-113: a test that never runs backs nothing, a
//! gated test is reported as gated, and unread criteria are named.

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::coverage::{compute, CoverageMatrixStatus, CoverageReport};
use quire_rs::evidence::{strict_decision, StrictCause, WaiverPolicy};
use quire_rs::symbols::{extract_file, extract_tree, trace};
use quire_rs::traceability::SourceLanguage;
use quire_rs::{Registry, Spec};

const HEADER: &str = "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n";
const TABLE: &str = "| ID | Criteria | Verification |\n|----|----------|--------------|\n\
                     | FR-001-AC-1 | The system shall do it. | Test |\n";

fn tmpdir(suffix: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    path.push(format!(
        "quire-rs-never-run-{}-{suffix}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("mkdir");
    path
}

fn write(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, body).expect("write");
}

fn report(suffix: &str, fr_body: &str, sources: &[(&str, &str)]) -> CoverageReport {
    let root = tmpdir(suffix);
    let (scope, source) = (root.join("spec"), root.join("code"));
    write(&scope.join("FR-001.md"), &format!("{HEADER}{fr_body}"));
    fs::create_dir_all(&source).expect("mkdir");
    for (path, body) in sources {
        write(&source.join(path), body);
    }
    let module =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/iso-obligations");
    let registry = Registry::load_module(&module).expect("load module");
    let graph = trace::bind(
        &extract_tree(&source),
        registry.traceability().expect("model"),
    );
    compute(&Spec::from_path(&scope), &registry, &graph, &scope).expect("compute")
}

fn criteria(sources: &[(&str, &str)], suffix: &str) -> CoverageReport {
    report(
        suffix,
        &format!("## Acceptance Criteria\n\n{TABLE}"),
        sources,
    )
}

fn status(report: &CoverageReport) -> CoverageMatrixStatus {
    report.coverage_matrix[0].criteria[0].status
}

fn test_fn(name: &str, attributes: &str) -> String {
    format!("#[trace(\"FR-001-AC-1\")]\n#[test]\n{attributes}fn {name}() {{}}\n")
}

#[trace("FR-050-AC-88", "FR-051-AC-113")]
#[test]
fn a_test_that_never_runs_backs_nothing() {
    let cases: &[(&str, String)] = &[
        ("ignore", test_fn("t", "#[ignore]\n")),
        ("ignore-blank", format!("#[ignore]\n\n{}", test_fn("t", ""))),
        ("cfg-any", test_fn("t", "#[cfg(any())]\n")),
        ("cfg-nested", test_fn("t", "#[cfg(all(unix, any()))]\n")),
        ("cfg-not-test", test_fn("t", "#[cfg(not(test))]\n")),
        ("cfg-false", test_fn("t", "#[cfg(false)]\n")),
        (
            "cfg-attr-ignore",
            test_fn("t", "#[cfg_attr(all(), ignore)]\n"),
        ),
        (
            "cfg-attr-cfg",
            test_fn("t", "#[cfg_attr(test, cfg(any()))]\n"),
        ),
        (
            "mod",
            format!("#[cfg(any())]\nmod dead {{\n{}}}\n", test_fn("t", "")),
        ),
        (
            "inner-mod",
            format!("mod dead {{\n#![cfg(any())]\n{}}}\n", test_fn("t", "")),
        ),
        ("file", format!("#![cfg(any())]\n{}", test_fn("t", ""))),
        (
            "proptest",
            "#[cfg(any())]\nproptest! {\n    #[trace(\"FR-001-AC-1\")]\n    #[test]\n    \
             fn t(a in 0..1) {}\n}\n"
                .to_string(),
        ),
    ];
    for (name, source) in cases {
        let report = criteria(&[("lib.rs", source)], name);
        assert_eq!(report.totals.backed, 0, "{name}");
        assert!(!report.unbacked_rows.is_empty(), "{name}");
        assert_eq!(
            status(&report),
            CoverageMatrixStatus::TaggedByIgnoredTest,
            "{name}"
        );
    }
}

#[trace("FR-050-AC-88", "FR-051-AC-113")]
#[test]
fn a_module_declaration_that_never_compiles_reaches_its_file() {
    let dead = test_fn("t", "");
    for (name, declaring, lib, path) in [
        (
            "file-mod",
            "lib.rs",
            "#[cfg(any())]\nmod dead;\n",
            "dead.rs",
        ),
        (
            "dir-mod",
            "lib.rs",
            "#[cfg(any())]\nmod dead;\n",
            "dead/mod.rs",
        ),
        (
            "path-attr",
            "lib.rs",
            "#[cfg(any())]\n#[path = \"other.rs\"]\nmod dead;\n",
            "other.rs",
        ),
        (
            "inline-parent",
            "lib.rs",
            "#[cfg(any())]\nmod outer {\n    mod dead;\n}\n",
            "outer/dead.rs",
        ),
        (
            "test-root",
            "tests/main.rs",
            "#[cfg(any())]\nmod dead;\n",
            "tests/dead.rs",
        ),
    ] {
        let report = criteria(&[(declaring, lib), (path, &dead)], name);
        assert_eq!(report.totals.backed, 0, "{name}");
    }
    let transitive = criteria(
        &[
            ("lib.rs", "#[cfg(any())]\nmod a;\n"),
            ("a.rs", "mod b;\n"),
            ("a/b.rs", &dead),
        ],
        "transitive",
    );
    assert_eq!(transitive.totals.backed, 0);
}

#[trace("FR-050-AC-88", "FR-051-AC-113", "FR-050-AC-49")]
#[test]
fn a_gated_test_backs_and_reads_as_gated_and_a_running_one_as_tagged() {
    for (name, source) in [
        ("feature", test_fn("t", "#[cfg(feature = \"x\")]\n")),
        ("platform", test_fn("t", "#[cfg(unix)]\n")),
        ("maybe-ignored", test_fn("t", "#[cfg_attr(miri, ignore)]\n")),
        (
            "gated-and-ignored-siblings",
            test_fn("a", "#[ignore]\n") + &test_fn("b", "#[cfg(unix)]\n"),
        ),
    ] {
        let report = criteria(&[("lib.rs", &source)], name);
        assert_eq!(report.totals.backed, 1, "{name}");
        assert_eq!(status(&report), CoverageMatrixStatus::Gated, "{name}");
    }
    for (name, source) in [
        (
            "mixed",
            test_fn("a", "#[ignore]\n") + &test_fn("b", "#[cfg(unix)]\n") + &test_fn("c", ""),
        ),
        (
            "cfg-test",
            format!("#[cfg(test)]\nmod tests {{\n{}}}\n", test_fn("t", "")),
        ),
        (
            "cfg-all-test",
            test_fn("t", "#[cfg(all(test, not(any())))]\n"),
        ),
        ("cfg-not-kani", test_fn("t", "#[cfg(not(kani))]\n")),
        (
            "cfg-attr-never",
            test_fn("t", "#[cfg_attr(any(), ignore)]\n"),
        ),
        (
            "cfg-attr-unknown-without-ignore",
            test_fn("t", "#[cfg_attr(feature = \"x\", allow(dead_code))]\n"),
        ),
    ] {
        let report = criteria(&[("lib.rs", &source)], name);
        assert_eq!(status(&report), CoverageMatrixStatus::Tagged, "{name}");
    }
    let twice = criteria(
        &[
            (
                "lib.rs",
                "#[cfg(feature = \"x\")]\nmod a;\n#[cfg(not(feature = \"x\"))]\n\
                 #[path = \"a.rs\"]\nmod b;\n#[path = \"a.rs\"]\nmod c;\n",
            ),
            ("a.rs", &test_fn("t", "")),
        ],
        "declared-twice",
    );
    assert_eq!(status(&twice), CoverageMatrixStatus::Tagged);
}

#[trace("FR-050-AC-89")]
#[test]
fn unread_criteria_are_named_and_refused() {
    for (name, body) in [
        ("misspelled", format!("## Acceptance Criterias\n\n{TABLE}")),
        ("absent", "## Description\n\nIt does.\n".to_string()),
        ("empty", "## Acceptance Criteria\n\n".to_string()),
        (
            "bullets",
            "## Acceptance Criteria\n\n- FR-001-AC-1 it does\n".to_string(),
        ),
        (
            "no-id-column",
            format!(
                "## Acceptance Criteria\n\n{}",
                TABLE.replace("| ID |", "| Ident |")
            ),
        ),
    ] {
        let report = report(name, &body, &[]);
        let unread: Vec<_> = report
            .unread_documents
            .iter()
            .map(|unread| (unread.path.as_str(), unread.reason.as_str()))
            .collect();
        assert_eq!(unread, [("FR-001.md", "criteria-not-read")], "{name}");
        assert!(report.require_all_read().is_err(), "{name}");
    }
    let good = format!("## Acceptance Criteria\n\n{TABLE}");
    let dropped = TABLE.replace("AC-1", "AC-2");
    let second = report(
        "second",
        &format!("{good}\n## Acceptance Criterias\n\n{dropped}"),
        &[],
    );
    assert_eq!(second.unread_documents.len(), 1);
    assert!(second.require_all_read().is_err());
    let header_only = TABLE.replace("| FR-001-AC-1 | The system shall do it. | Test |\n", "");
    let no_rows = report(
        "no-rows",
        &format!("{good}\n## Acceptance Criterias\n\n{header_only}"),
        &[],
    );
    assert!(no_rows.unread_documents.is_empty());
    let control = criteria(&[("lib.rs", &test_fn("t", ""))], "control");
    assert!(control.unread_documents.is_empty());
}

/// A table with its header and no row: the requirement is in no count.
#[trace("FR-050-AC-90")]
#[test]
fn a_requirement_without_a_criterion_is_named_and_refused() {
    let header_only = TABLE.replace("| FR-001-AC-1 | The system shall do it. | Test |\n", "");
    let empty = format!("## Acceptance Criteria\n\n{header_only}");
    let named = report("no-row", &empty, &[]);
    let [unread] = named.unread_documents.as_slice() else {
        panic!("one document: {:?}", named.unread_documents);
    };
    assert_eq!(unread.path, "FR-001.md");
    assert_eq!(unread.reason.as_str(), "criteria-not-read");
    assert_eq!(
        unread.message,
        "it states no criterion: the table under 'Acceptance Criteria' has no row"
    );
    assert!(named.require_all_read().is_err());

    // One table of the section with a row is enough.
    for body in [
        format!("{empty}\nAnd also:\n\n{TABLE}"),
        format!("## Acceptance Criteria\n\n{TABLE}\nAnd also:\n\n{header_only}"),
    ] {
        let read = report("one-row", &body, &[]);
        assert!(read.unread_documents.is_empty(), "{body}");
    }
}

/// Two requirements that say the opposite under one number: the one test
/// would back both.
#[trace("FR-050-AC-91", "FR-050-AC-84")]
#[test]
fn one_number_for_two_requirements_is_reported_and_fails_strict() {
    let fr = |id: &str, criterion: &str| {
        let table = TABLE.replace("FR-001-AC-1", criterion);
        let header = HEADER.replace("FR-001", id);
        format!("{header}## Acceptance Criteria\n\n{table}")
    };
    let module =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/iso-obligations");
    let registry = Registry::load_module(&module).expect("load module");
    let mark = test_fn("t", "").replace("FR-001-AC-1", "FR-002-AC-1");
    let named = |documents: &[(&str, String)]| {
        let root = tmpdir(&format!("numbers-{}", documents.len()));
        let (scope, source) = (root.join("spec"), root.join("code"));
        for (path, text) in documents {
            write(&scope.join(path), text);
        }
        write(&source.join("lib.rs"), &mark);
        let model = registry.traceability().expect("model");
        let graph = trace::bind(&extract_tree(&source), model);
        let spec = Spec::from_path(&scope);
        let report = compute(&spec, &registry, &graph, &scope).expect("compute");
        let found: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|found| found.reason == "repeated-document-id")
            .map(|found| (found.path.clone().unwrap(), found.message.clone()))
            .collect();
        let refused = strict_decision(&report, &[], WaiverPolicy::Reject)
            .is_err_and(|r| r.inherited.contains(&StrictCause::RepeatedDocumentIds));
        assert_eq!(refused, !found.is_empty());
        found
    };
    let one = ("a.md", fr("FR-002", "FR-002-AC-1"));
    let other = ("b.md", fr("FR-002", "FR-002-AC-1"));
    let third = ("c.md", fr("FR-002", "FR-002-AC-2"));
    let expected = |path: &str| (path.into(), format!("{path}: FR-002 is the id of a.md too"));
    // Whatever the order in which they are given.
    assert_eq!(
        named(&[third, other, one.clone()]),
        [expected("b.md"), expected("c.md")]
    );
    let next = ("b.md", fr("FR-003", "FR-003-AC-1"));
    assert_eq!(named(&[one, next]), []);
}

const OPTIONAL_SECTION_MODULE: &str = r"name: optional-constraints
version: 0.1.0
artifact_types:
- name: FR
  grammar_ref: iso-spec-core
traceability:
  trace_targets:
  - name: acceptance-criterion
    archetype: FR
    section: Acceptance Criteria
    id_column: ID
  - name: constraint
    archetype: FR
    section: Constraints
    id_column: ID
    required: false
  obligations:
  - name: acceptance-criterion
    target: acceptance-criterion
    statement_column: Criteria
    method_column: Verification
  - name: constraint
    target: constraint
    statement_column: Criteria
    method_column: Verification
";

#[trace("FR-050-AC-89")]
#[test]
fn a_misspelled_optional_section_is_named_and_an_absent_one_is_not() {
    let root = tmpdir("optional");
    write(&root.join("module/manifest.yaml"), OPTIONAL_SECTION_MODULE);
    let registry = Registry::load_module(&root.join("module")).expect("load module");
    let scope = root.join("spec");
    let good = format!("{HEADER}## Acceptance Criteria\n\n{TABLE}");
    let unread = |body: &str| {
        write(&scope.join("FR-001.md"), body);
        let graph = trace::bind(
            &extract_tree(&root.join("module")),
            registry.traceability().expect("model"),
        );
        compute(&Spec::from_path(&scope), &registry, &graph, &scope)
            .expect("compute")
            .unread_documents
            .len()
    };
    assert_eq!(unread(&good), 0, "an absent optional section");
    let dropped = TABLE.replace("AC-1", "CON-1");
    assert_eq!(unread(&format!("{good}\n## Constraint\n\n{dropped}")), 1);
}

/// An optional section can hold plain sentences: they were "not read".
#[trace("FR-050-AC-93")]
#[test]
fn plain_sentences_in_an_optional_section_are_not_unread_criteria() {
    let root = tmpdir("prose");
    write(&root.join("module/manifest.yaml"), OPTIONAL_SECTION_MODULE);
    let registry = Registry::load_module(&root.join("module")).expect("load module");
    let scope = root.join("spec");
    let good = format!("{HEADER}## Acceptance Criteria\n\n{TABLE}");
    let answer = |body: &str| {
        write(&scope.join("FR-001.md"), body);
        let model = registry.traceability().expect("model");
        let graph = trace::bind(&extract_tree(&root.join("module")), model);
        let report = compute(&Spec::from_path(&scope), &registry, &graph, &scope).expect("compute");
        let is_said = (report.diagnostics.iter()).any(|d| d.reason == "section-holds-no-table");
        (report.unread_documents.len(), is_said)
    };
    for text in [
        "The answer comes in one second.",
        "- The answer comes in one second.\n- It is UTF-8.",
        "1. The answer comes in 1 second.",
        "SHA-256 is the only digest.\n\n`UTF-8` text only.",
        "- The producer supports one engine; FR-059 and\n  FR-060 remain open, see\n  PLAT-2396.",
        "The limits of FR-001-AC-1 and (FR-174), in part, hold here at 5:30.",
        "Step 1: stop. Step 2: wait.",
        "SHA-256: the only digest.",
        "- ISO-27001: applies.\n- UTF-8: always.",
    ] {
        let found = answer(&format!("{good}\n## Constraints\n\n{text}\n"));
        assert_eq!(found, (0, true), "{text}");
    }
    for text in [
        "- CON-1: it stops.",
        "It is fast.\n\n1. **FR-001-CON-1** it stops.",
        "CON-1 it stops.",
        "It stops, which is FR-001-CON-1.",
        "### More\n\n* `CON-1` it stops.",
        "Constraint CON-1: it stops.",
        "- CON-1a: it stops.",
        "C1. It stops.",
        "- con 1: it stops.",
        "- R-7: it stops.",
        "Constraint 1 is that it stops.",
    ] {
        let found = answer(&format!("{good}\n## Constraints\n\n{text}\n"));
        assert_eq!(found, (1, true), "{text}");
    }
    let prose = format!("{HEADER}## Acceptance Criteria\n\nIt stops.\n");
    assert_eq!(answer(&prose).0, 1, "a required section");
}

/// The FR of [`OPTIONAL_SECTION_MODULE`] has to state criteria below this
/// heading, and an NFR may.
const TWO_KINDS: [(&str, &str); 2] = [
    (
        "artifact_types:\n",
        "artifact_types:\n- name: NFR\n  grammar_ref: iso-spec-core\n",
    ),
    (
        "  obligations:\n",
        "  - name: nfr-criterion\n    archetype: NFR\n    section: Acceptance Criteria\n    \
         id_column: ID\n    required: false\n  obligations:\n  - name: nfr-criterion\n    \
         target: nfr-criterion\n    statement_column: Criteria\n    \
         method_column: Verification\n",
    ),
];

fn report_of_two_kinds(name: &str, documents: &[(&str, String)]) -> CoverageReport {
    let root = tmpdir(name);
    let module = TWO_KINDS
        .iter()
        .fold(OPTIONAL_SECTION_MODULE.to_string(), |module, (from, to)| {
            module.replacen(from, to, 1)
        });
    write(&root.join("module/manifest.yaml"), &module);
    let registry = Registry::load_module(&root.join("module")).expect("load module");
    let scope = root.join("spec");
    for (path, text) in documents {
        write(&scope.join(path), text);
    }
    let model = registry.traceability().expect("model");
    let graph = trace::bind(&extract_tree(&root.join("module")), model);
    compute(&Spec::from_path(&scope), &registry, &graph, &scope).expect("compute")
}

#[trace("FR-050-AC-93")]
#[test]
fn sentences_below_a_heading_that_promises_criteria_are_unread() {
    let nfr = HEADER.replace("FR", "NFR");
    for text in [
        "It stops.",
        "- It stops.\n- It waits.",
        "Criterion: it stops.",
    ] {
        let nfr = format!("{nfr}## Acceptance Criteria\n\n{text}\n");
        let report = report_of_two_kinds("promise", &[("NFR-001.md", nfr)]);
        let unread: Vec<_> = (report.unread_documents.iter())
            .map(|unread| unread.path.as_str())
            .collect();
        assert_eq!(unread, ["NFR-001.md"], "{text}");
    }
}

/// The heading with a colon or a note behind it was in no finding, and neither
/// were the sentences below it.
#[trace("FR-050-AC-94")]
#[test]
fn a_criteria_heading_with_a_note_behind_it_is_unread() {
    let table = TABLE.replace("FR-001", "NFR-001");
    for heading in [
        "Acceptance Criteria:",
        "Acceptance Criteria (AC)",
        "Acceptance Criteria (AC):",
        "Aceptance Criteria",
    ] {
        for text in ["It stops.", "- It stops.\n- It waits.", table.as_str()] {
            let nfr = HEADER.replace("FR", "NFR") + &format!("## {heading}\n\n{text}\n");
            let report = report_of_two_kinds("note", &[("NFR-001.md", nfr)]);
            let [unread] = report.unread_documents.as_slice() else {
                panic!("{heading}, {text}: {:?}", report.unread_documents);
            };
            assert!(unread.message.contains(heading), "{}", unread.message);
        }
    }
    for body in [
        "## Acceptance Criteria (AC)\n",
        "## Notes (AC)\n\nIt stops.\n",
        "## Criteria of others\n\nIt stops.\n",
    ] {
        let nfr = HEADER.replace("FR", "NFR") + body;
        let report = report_of_two_kinds("no-note", &[("NFR-001.md", nfr)]);
        assert!(report.unread_documents.is_empty(), "{body}");
    }
}

/// A criterion written below its table was in no count and no finding.
#[trace("FR-049-AC-37", "FR-050-AC-84")]
#[test]
fn a_criterion_in_a_line_below_the_table_is_reported_and_fails_strict() {
    let read = format!("{HEADER}## Acceptance Criteria\n\n{TABLE}");
    let of = |name: &str, below: &str| {
        let text = format!("{read}\n{below}\n");
        let report = report_of_two_kinds(name, &[("FR-001.md", text)]);
        let found: Vec<_> = (report.diagnostics.iter())
            .filter(|found| found.reason == "id-outside-id-column")
            .map(|found| (found.value.clone().unwrap_or_default(), found.line))
            .collect();
        let refused = strict_decision(&report, &[], WaiverPolicy::Reject)
            .is_err_and(|refusal| !refusal.inherited.is_empty());
        assert_eq!(refused, !found.is_empty(), "{below}");
        found
    };
    let line = Some(read.lines().count() + 2);
    for below in [
        "- FR-001-AC-3: It holds.",
        "**FR-001-AC-3** It holds.",
        "* `FR-001-AC-3` It holds.",
        "1. FR-001-AC-3 - it holds.",
        "FR-001-AC-3. It holds.",
        "- [FR-001-AC-3](#x) It holds.",
        "- [ ] FR-001-AC-3 It holds.",
        "- AC-3: It holds.",
        "Criterion AC-3: it holds.",
        "- **FR-001-AC-3**: is the valve shut, it holds.",
        "- FR-001-AC-3",
    ] {
        let found = of("line", below);
        assert_eq!(found, [("FR-001-AC-3".to_string(), line)], "{below}");
    }
    for below in [
        "It holds at night.",
        "- FR-001-AC-1: see the drawing.",
        "FR-001-AC-3 is withdrawn. Its row is removed.",
        "FR-001-AC-3 and FR-001-AC-4 are withdrawn.",
        "FR-001-AC-3, FR-001-AC-4 and AC-5 are withdrawn.",
        "- **FR-001-AC-3** (RETIRED): It held.",
        "- FR-001-AC-3: withdrawn.",
        "- FR-002-AC-3: the same limit holds.",
        "- SHA-256: the only digest.",
        "The limit of FR-001-AC-3 was lower.",
        "```\nFR-001-AC-3: It holds.\n```",
        "<!-- FR-001-AC-3: It holds. -->",
        "## Notes\n\n- FR-001-AC-3: It holds.",
    ] {
        assert_eq!(of("sentence", below), [], "{below}");
    }
}

/// The same number in a table of another kind was in no finding.
#[trace("FR-050-AC-92")]
#[test]
fn one_criterion_id_in_two_kinds_of_tables_is_reported() {
    let table = format!("## Acceptance Criteria\n\n{TABLE}");
    let fr = format!("{HEADER}{table}");
    let of = |name: &str, documents: &[(&str, String)]| {
        let report = report_of_two_kinds(name, documents);
        (report.diagnostics.iter())
            .filter(|found| found.reason == "repeated-row-id")
            .map(|found| (found.path.clone().unwrap_or_default(), found.line))
            .collect::<Vec<_>>()
    };
    let again = |text: &str| Some(text.lines().count());
    let constraints = TABLE.replace("do it", "never do it");

    let other = format!("{}{table}", HEADER.replace("FR", "NFR"));
    let documents = [("a.md", fr.clone()), ("b.md", other.clone())];
    assert_eq!(of("nfr", &documents), [("b.md".into(), again(&other))]);

    let below = HEADER.replace("FR-001", "FR-002") + "## Constraints\n\n" + &constraints;
    let documents = [("a.md", fr.clone()), ("b.md", below.clone())];
    let found = of("other", &documents);
    assert_eq!(found, [("b.md".into(), again(&below))]);

    let twice = format!("{fr}\n## Constraints\n\n{constraints}");
    let found = of("same", &[("a.md", twice.clone())]);
    assert_eq!(found, [("a.md".into(), again(&twice))]);

    let own = format!("{fr}\n## Constraints\n\n{}", TABLE.replace("AC-1", "CON-1"));
    assert_eq!(of("clean", &[("a.md", own)]), []);
}

fn run_states(path: &str, language: SourceLanguage, source: &str) -> Vec<(String, bool, bool)> {
    extract_file(path, language, source)
        .symbols
        .into_iter()
        .filter(|symbol| symbol.kind.as_str() == "test_function")
        .map(|symbol| (symbol.qualified_name, symbol.ignored, symbol.gated))
        .collect()
}

fn expect(states: Vec<(String, bool, bool)>, expected: &[(&str, bool, bool)]) {
    for (name, ignored, gated) in expected {
        let found = states
            .iter()
            .find(|(qualified, ..)| qualified.ends_with(name))
            .unwrap_or_else(|| panic!("no symbol {name} in {states:?}"));
        assert_eq!((found.1, found.2), (*ignored, *gated), "{name}");
    }
}

#[cfg(feature = "python-symbols")]
#[trace("FR-051-AC-27")]
#[test]
fn python_skip_forms_are_ignored_or_gated() {
    let source = "import pytest\n\n\
        @pytest.mark.skipif(True, reason='x')\ndef test_never():\n    pass\n\n\
        @pytest.mark.xfail(run=False)\ndef test_not_run():\n    pass\n\n\
        @pytest.mark.skipif(sys.platform == 'win32', reason='x')\ndef test_maybe():\n    pass\n\n\
        @pytest.mark.skipif(False, reason='x')\ndef test_always():\n    pass\n\n\
        @pytest.mark.xfail\ndef test_xfail():\n    pass\n";
    expect(
        run_states("test_a.py", SourceLanguage::Python, source),
        &[
            ("test_never", true, false),
            ("test_not_run", true, false),
            ("test_maybe", false, true),
            ("test_always", false, false),
            ("test_xfail", false, false),
        ],
    );
    let xfail = "import pytest\n\n\
        @pytest.mark.xfail(run=False, reason='a, b')\ndef test_bare():\n    pass\n\n\
        @pytest.mark.xfail(True, run=False)\ndef test_true():\n    pass\n\n\
        @pytest.mark.xfail(condition=True, run=False)\ndef test_keyword_true():\n    pass\n\n\
        @pytest.mark.xfail(False, run=False)\ndef test_false():\n    pass\n\n\
        @pytest.mark.xfail(run=False, condition=False)\ndef test_keyword_false():\n    pass\n\n\
        @pytest.mark.xfail(sys.platform == 'win32', run=False)\ndef test_cond():\n    pass\n\n\
        @pytest.mark.xfail(run=False, condition=sys.maxsize > 1)\ndef test_keyword_cond():\n    pass\n\n\
        @pytest.mark.xfail(sys.platform == 'win32')\ndef test_runs():\n    pass\n";
    expect(
        run_states("test_c.py", SourceLanguage::Python, xfail),
        &[
            ("test_bare", true, false),
            ("test_true", true, false),
            ("test_keyword_true", true, false),
            ("test_false", false, false),
            ("test_keyword_false", false, false),
            ("test_cond", false, true),
            ("test_keyword_cond", false, true),
            ("test_runs", false, false),
        ],
    );
    let module = "import pytest\npytestmark = pytest.mark.xfail(sys.flag, run=False)\n\
                  def test_module():\n    pass\n";
    expect(
        run_states("test_d.py", SourceLanguage::Python, module),
        &[("test_module", false, true)],
    );
    let undotted = "from unittest import skipIf\n\n\
        @skipIf(True, 'r')\ndef test_undotted():\n    pass\n";
    expect(
        run_states("test_e.py", SourceLanguage::Python, undotted),
        &[("test_undotted", true, false)],
    );
    let listed = "import pytest\npytestmark = [pytest.mark.slow, pytest.mark.skip]\n\
                  def test_listed():\n    pass\n";
    expect(
        run_states("test_b.py", SourceLanguage::Python, listed),
        &[("test_listed", true, false)],
    );
}

#[cfg(feature = "python-symbols")]
#[trace("FR-051-AC-27", "FR-050-AC-88")]
#[test]
fn python_keyword_conditions_and_class_marks_are_read() {
    let keyword = "import pytest\nimport unittest\n\n\
        @pytest.mark.skipif(condition=True, reason='x')\ndef test_kw_true():\n    pass\n\n\
        @pytest.mark.skipif(reason='x', condition=False)\ndef test_kw_false():\n    pass\n\n\
        @pytest.mark.skipif(condition=sys.flag, reason='x')\ndef test_kw_cond():\n    pass\n\n\
        @pytest.mark.skipif(reason='x')\ndef test_no_condition():\n    pass\n\n\
        @unittest.skipIf(condition=True, reason='x')\ndef test_if_true():\n    pass\n\n\
        @unittest.skipIf(condition=False, reason='x')\ndef test_if_false():\n    pass\n\n\
        @unittest.skipUnless(condition=False, reason='x')\ndef test_unless_false():\n    pass\n\n\
        @unittest.skipUnless(condition=True, reason='x')\ndef test_unless_true():\n    pass\n";
    expect(
        run_states("test_k.py", SourceLanguage::Python, keyword),
        &[
            ("test_kw_true", true, false),
            ("test_kw_false", false, false),
            ("test_kw_cond", false, true),
            ("test_no_condition", true, false),
            ("test_if_true", true, false),
            ("test_if_false", false, false),
            ("test_unless_false", true, false),
            ("test_unless_true", false, false),
        ],
    );
    let classes = "import pytest\n\n\
        class TestSkipped:\n    pytestmark = pytest.mark.skip(reason='x')\n\
        \x20   def test_skipped(self):\n        pass\n\
        \x20   class TestInner:\n        def test_inner(self):\n            pass\n\n\
        class TestListed:\n    pytestmark = [pytest.mark.slow, pytest.mark.skipif(condition=True)]\n\
        \x20   def test_listed(self):\n        pass\n\n\
        class TestGated:\n    pytestmark = (pytest.mark.skipif(sys.flag, reason='x'),)\n\
        \x20   def test_gated(self):\n        pass\n\n\
        class TestRuns:\n    pytestmark = [pytest.mark.slow, pytest.mark.skipif(False)]\n\
        \x20   def test_runs(self):\n        pass\n\n\
        def test_outside():\n    pass\n";
    expect(
        run_states("test_l.py", SourceLanguage::Python, classes),
        &[
            ("test_skipped", true, false),
            ("test_inner", true, false),
            ("test_listed", true, false),
            ("test_gated", false, true),
            ("test_runs", false, false),
            ("test_outside", false, false),
        ],
    );
    let module = "import pytest\npytestmark = [pytest.mark.skipif(condition=True, reason='x')]\n\
                  def test_module_never():\n    pass\n";
    expect(
        run_states("test_m.py", SourceLanguage::Python, module),
        &[("test_module_never", true, false)],
    );
    let aliased = "import pytest\nimport unittest\nfrom pytest import mark\n\n\
        skipif = pytest.mark.skipif(sys.flag, reason='x')\n\
        skipIf = unittest.skipIf(sys.flag, 'x')\n\
        xfail = pytest.mark.xfail(sys.flag)\n\n\
        @skipif\ndef test_alias_bare():\n    pass\n\n\
        @skipif(reason='y')\ndef test_alias_reason():\n    pass\n\n\
        @skipif(True)\ndef test_alias_true():\n    pass\n\n\
        @skipif(condition=True)\ndef test_alias_kw_true():\n    pass\n\n\
        @skipIf\ndef test_alias_camel():\n    pass\n\n\
        @xfail(run=False)\ndef test_alias_xfail():\n    pass\n\n\
        @pytest.mark.skipif\ndef test_written_bare():\n    pass\n\n\
        @mark.skipif(reason='x')\ndef test_imported_mark():\n    pass\n";
    expect(
        run_states("test_n.py", SourceLanguage::Python, aliased),
        &[
            ("test_alias_bare", false, true),
            ("test_alias_reason", false, true),
            ("test_alias_true", true, false),
            ("test_alias_kw_true", true, false),
            ("test_alias_camel", false, true),
            ("test_alias_xfail", false, true),
            ("test_written_bare", true, false),
            ("test_imported_mark", true, false),
        ],
    );
    let aliased_module = "import pytest\nskipif = pytest.mark.skipif(sys.flag, reason='x')\n\
                          pytestmark = skipif\ndef test_alias_module():\n    pass\n";
    expect(
        run_states("test_o.py", SourceLanguage::Python, aliased_module),
        &[("test_alias_module", false, true)],
    );
}

#[cfg(feature = "typescript-symbols")]
#[trace("FR-051-AC-27")]
#[test]
fn typescript_skip_forms_are_ignored_or_gated() {
    let source = "it.todo('todo', () => {});\ntest.fixme('fixme', () => {});\n\
                  it.skipIf(ci)('skip-if', () => {});\ndescribe.runIf(ci)('s', () => { it('run-if', () => {}); });\n\
                  it('plain', () => {});\n";
    expect(
        run_states("a.test.ts", SourceLanguage::Typescript, source),
        &[
            ("todo", true, false),
            ("fixme", true, false),
            ("skip-if", false, true),
            ("run-if", false, true),
            ("plain", false, false),
        ],
    );
}

#[cfg(feature = "go-symbols")]
#[trace("FR-051-AC-27")]
#[test]
fn a_go_build_constraint_gates_its_file() {
    let body = "package a\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) {}\n";
    expect(
        run_states(
            "a_test.go",
            SourceLanguage::Go,
            &format!("//go:build integration\n\n{body}"),
        ),
        &[("TestA", false, true)],
    );
    expect(
        run_states("a_test.go", SourceLanguage::Go, body),
        &[("TestA", false, false)],
    );
}

#[cfg(feature = "java-symbols")]
#[trace("FR-051-AC-27")]
#[test]
fn a_java_conditional_annotation_gates() {
    let source = "class A {\n  @Test\n  @EnabledOnOs(OS.LINUX)\n  void gated() {}\n  \
                  @Test\n  void plain() {}\n}\n\
                  @DisabledIfSystemProperty(named = \"a\", matches = \"b\")\nclass B {\n  \
                  @Test\n  void inherited() {}\n}\n";
    expect(
        run_states("A.java", SourceLanguage::Java, source),
        &[
            ("gated", false, true),
            ("plain", false, false),
            ("inherited", false, true),
        ],
    );
}

#[cfg(feature = "csharp-symbols")]
#[trace("FR-051-AC-27")]
#[test]
fn a_csharp_conditional_skip_gates() {
    let source = "class A {\n  [Fact(Skip = \"x\", SkipWhen = nameof(Ci))]\n  \
                  public void Gated() {}\n}\n";
    expect(
        run_states("A.cs", SourceLanguage::Csharp, source),
        &[("Gated", false, true)],
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-114")]
#[test]
fn an_empty_googletest_prefix_leaves_its_file_readable() {
    let body = "#include <gtest/gtest.h>\n\
                class Suite : public testing::TestWithParam<int> {};\n\
                // Trace: FR-001-AC-1\n\
                TEST_P(Suite, Works) { EXPECT_TRUE(true); }\n";
    for instantiation in [
        "INSTANTIATE_TEST_SUITE_P(, Suite, testing::Values(1));\n",
        "INSTANTIATE_TEST_SUITE_P( /* none */ ,\n    Suite, testing::Values(1, 2));\n",
        "INSTANTIATE_TEST_CASE_P(, Suite, testing::Values(1));\n",
    ] {
        let source = format!("{body}{instantiation}");
        let extraction = extract_file("a_test.cpp", SourceLanguage::Cpp, &source);
        assert!(extraction.diagnostics.is_empty(), "{instantiation}");
        assert!(
            extraction
                .symbols
                .iter()
                .any(|symbol| symbol.kind.as_str() == "test_function"),
            "{instantiation}"
        );
    }
    for broken in [
        "INSTANTIATE_TEST_SUITE_P(, Suite, testing::Values(1);\n}}}\n",
        "other(, x);\n",
    ] {
        let source = format!("{body}{broken}");
        let extraction = extract_file("a_test.cpp", SourceLanguage::Cpp, &source);
        assert!(
            extraction.diagnostics.iter().any(|d| d.unread.is_some()),
            "{broken}"
        );
    }
}

#[cfg(feature = "typescript-symbols")]
#[trace("FR-051-AC-27")]
#[test]
fn a_literal_condition_decides_a_typescript_skip() {
    let source = "it.skipIf(true)('skip-true', () => {});\nit.runIf(false)('run-false', () => {});\n\
                  it.skipIf(false)('skip-false', () => {});\nit.runIf(true)('run-true', () => {});\n";
    expect(
        run_states("a.test.ts", SourceLanguage::Typescript, source),
        &[
            ("skip-true", true, false),
            ("run-false", true, false),
            ("skip-false", false, false),
            ("run-true", false, false),
        ],
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-115", "FR-051-AC-70")]
#[test]
fn a_c_conditional_gates_and_if_0_never_runs() {
    let source = "#include \"unity.h\"\n#ifndef A_H\n#define A_H\nvoid guarded(void) {}\n\
                  #ifdef FEATURE\nvoid gated(void) {}\n#endif\n#if 0\nvoid off(void) {}\n\
                  #endif\n#endif\nint main(void) { UNITY_BEGIN(); RUN_TEST(guarded); \
                  RUN_TEST(gated); return UNITY_END(); }\n";
    let states = run_states("a.c", SourceLanguage::C, source);
    assert!(
        states.iter().all(|(name, ..)| !name.ends_with("off")),
        "{states:?}"
    );
    expect(states, &[("guarded", false, false), ("gated", false, true)]);
}

#[trace("FR-051-AC-115")]
#[test]
fn a_cargo_target_with_required_features_is_gated() {
    let manifest = "[package]\nname = \"p\"\n\n[[test]]\nname = \"slow\"\n\
                    required-features = [\"f\"]\n";
    let report = criteria(
        &[
            ("Cargo.toml", manifest),
            ("tests/slow/main.rs", "mod inner;\n"),
            ("tests/slow/inner.rs", &test_fn("t", "")),
        ],
        "required-features",
    );
    assert_eq!(status(&report), CoverageMatrixStatus::Gated);
}

#[trace("FR-050-AC-92", "FR-050-AC-84")]
#[test]
fn one_criterion_id_in_two_requirements_is_reported_and_fails_strict() {
    let fr = |id: &str, rows: &str| {
        let table = TABLE.replace("FR-001-AC-1", &format!("{id}-AC-1"));
        let header = HEADER.replace("FR-001", id);
        format!("{header}## Acceptance Criteria\n\n{table}{rows}")
    };
    let module =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/iso-obligations");
    let registry = Registry::load_module(&module).expect("load module");
    let mark = ["FR-001-AC-1", "FR-002-AC-1", "FR-003-AC-1"]
        .map(|id| test_fn(&id.to_lowercase().replace('-', "_"), "").replace("FR-001-AC-1", id))
        .join("\n");
    let named = |name: &str, documents: &[(&str, String)]| {
        let root = tmpdir(&format!("criteria-{name}"));
        let (scope, source) = (root.join("spec"), root.join("code"));
        for (path, text) in documents {
            write(&scope.join(path), text);
        }
        write(&source.join("lib.rs"), &mark);
        let model = registry.traceability().expect("model");
        let graph = trace::bind(&extract_tree(&source), model);
        let report = compute(&Spec::from_path(&scope), &registry, &graph, &scope).expect("compute");
        let found: Vec<_> = (report.diagnostics.iter())
            .filter(|found| found.reason == "repeated-row-id")
            .map(|found| (found.line.is_some(), found.message.clone()))
            .collect();
        let refused = strict_decision(&report, &[], WaiverPolicy::Reject)
            .is_err_and(|r| r.inherited.contains(&StrictCause::RepeatedRowIds));
        assert_eq!(refused, !found.is_empty(), "{found:?}");
        found
    };
    let one = ("a.md", fr("FR-001", ""));
    let two = ("b.md", fr("FR-002", ""));
    let opposite = "| FR-001-AC-1 | It never does. | Unit |\n";
    let clean = named("clean", &[one.clone(), two.clone()]);
    assert_eq!(clean, []);
    // Two documents with one id are a finding of their own.
    let copy = named("copy", &[one.clone(), ("b.md", fr("FR-001", ""))]);
    assert_eq!(copy, []);
    let line = |path: &str| {
        let text = one.1.lines().position(|l| l.contains("| FR-001-AC-1 |"));
        (
            true,
            format!(
                "{path}: FR-001-AC-1 is a row of a.md:{} too",
                text.unwrap() + 1
            ),
        )
    };
    let more = ("c.md", fr("FR-003", opposite));
    // Whatever the order in which they are given, and for each later document.
    let found = named(
        "three",
        &[more, ("b.md", fr("FR-002", opposite)), one.clone()],
    );
    assert_eq!(found, [line("b.md"), line("c.md")]);
}
