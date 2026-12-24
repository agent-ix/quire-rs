//! FR-099 for source other than Rust, and for changes that mix covered and
//! uncovered languages. Every test goes through the public `analyze`.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use quire_rs::impact::{
    analyze, covered_language, CallerSearchStatus, FileAnalysisStatus, FileChange, ImpactFinding,
    ImpactInput, ImpactReason, ImpactReport, LineRange, RevisionSide, SourceSnapshot, TagRelation,
    TestFilter,
};
use quire_rs::symbols::extract_file;
use quire_rs::symbols::trace::bind;
use quire_rs::symbols::trace_search::{search, Query};
use quire_rs::traceability::SourceLanguage;
use quire_rs::Registry;
use serde_json::{json, Value};

mod c_family;
mod csharp;
mod go;
mod java;

/// Quoted ids, as the published module declares them.
const IDS: &str = r#"((?:\s*"[^"]*"\s*,?)+)"#;
const KNOWN: [&str; 2] = ["FR-001-AC-1", "FR-001-AC-2"];

type Files<'a> = &'a [(&'a str, &'a str)];

fn verifies_forms() -> Vec<Value> {
    vec![
        json!({"name": "rust-trace", "language": "rust",
            "pattern": format!(r"#\[trace\({IDS}\)\]"), "template": "#[trace({ids})]"}),
        json!({"name": "pytest-trace", "language": "python",
            "pattern": format!(r"@pytest\.mark\.trace\({IDS}\)"),
            "template": "@pytest.mark.trace({ids})"}),
        json!({"name": "ts-trace", "language": "typescript",
            "pattern": format!(r"\btrace\({IDS}\)"), "template": "trace({ids})"}),
        comment_form("c", "trace"),
        comment_form("cpp", "trace"),
        json!({"name": "csharp-trace", "language": "csharp", "syntax": "csharp_attribute",
            "pattern": format!(r"Trace\({IDS}\)"), "template": "[Trace({ids})]"}),
        json!({"name": "java-trace", "language": "java", "syntax": "java_annotation",
            "pattern": format!(r"@Trace\({IDS}\)"), "template": "@Trace({ {ids} })"}),
        json!({"name": "go-trace", "language": "go", "syntax": "go_call",
            "pattern": r#"ixtrace\.Verifies\(\w+((?:, "[A-Z]+-[0-9]+-AC-[0-9]+")+)\)"#,
            "template": "ixtrace.Verifies(t, {ids})"}),
    ]
}

/// The C and C++ form `// <word>: FR-001-AC-1`.
fn comment_form(language: &str, word: &str) -> Value {
    json!({"name": format!("{language}-{word}"), "language": language, "syntax": "comment",
        "pattern": format!(r"//\s*{word}:\s*(FR-[0-9]+-AC-[0-9]+)$")})
}

fn registry(dir: &std::path::Path, markers: Vec<Value>) -> Registry {
    let implements = json!([
        {"name": "rust-implements", "language": "rust", "syntax": "rust_attribute",
            "pattern": format!(r"#\[implements\({IDS}\)\]"), "template": "#[implements({ids})]"},
        {"name": "py-implements", "language": "python", "syntax": "python_decorator",
            "pattern": format!(r"\A@implements\({IDS}\)"), "template": "@implements({ids})"},
        {"name": "ts-implements", "language": "typescript", "syntax": "typescript_decorator",
            "pattern": format!(r"\A@implementing\({IDS}\)"), "template": "@implementing({ids})"},
        {"name": "ts-wrapper", "language": "typescript", "syntax": "typescript_wrapper",
            "pattern": format!(r"\Aimplementing\({IDS}\)"), "template": "implementing({ids})"},
        comment_form("c", "implements"),
        comment_form("cpp", "implements"),
        {"name": "csharp-implements", "language": "csharp", "syntax": "csharp_attribute",
            "pattern": format!(r"Implements\({IDS}\)"), "template": "[Implements({ids})]"},
        {"name": "java-implements", "language": "java", "syntax": "java_annotation",
            "pattern": format!(r"@Implements\({IDS}\)"), "template": "@Implements({ {ids} })"},
        {"name": "go-implements", "language": "go", "syntax": "comment",
            "pattern": r"\A//ix:implements[ \t]+(FR-[0-9]+-AC-[0-9]+(?:,[ \t]*FR-[0-9]+-AC-[0-9]+)*)\z",
            "template": "//ix:implements {ids}"},
    ]);
    let manifest = json!({
        "name": "impact-languages", "version": "0.1.0", "artifact_types": [],
        "traceability": {"trace_tags": {"markers": markers, "implements": implements}}
    });
    std::fs::write(dir.join("manifest.yaml"), manifest.to_string()).unwrap();
    let registry = Registry::load_module(dir).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

fn snapshot(revision: &str, files: Files) -> SourceSnapshot {
    SourceSnapshot {
        revision: revision.into(),
        files: files
            .iter()
            .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
            .collect(),
    }
}

/// A change of every line of each file that differs.
fn whole_files(base: &SourceSnapshot, head: &SourceSnapshot) -> Vec<FileChange> {
    let lines = |text: &String| LineRange {
        start: 1,
        end: text.lines().count().max(1),
    };
    let paths: BTreeSet<&String> = base.files.keys().chain(head.files.keys()).collect();
    paths
        .into_iter()
        .filter(|path| base.files.get(*path) != head.files.get(*path))
        .map(|path| FileChange {
            path: path.clone(),
            base: base.files.get(path).map(lines),
            head: head.files.get(path).map(lines),
        })
        .collect()
}

fn run_with(
    markers: Vec<Value>,
    base: Files,
    head: Files,
    changes: Option<Vec<FileChange>>,
    depth: Option<usize>,
) -> ImpactReport {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path(), markers);
    let (base, head) = (snapshot("base", base), snapshot("head", head));
    let changes = changes.unwrap_or_else(|| whole_files(&base, &head));
    analyze(ImpactInput {
        base: Some(&base),
        head: Some(&head),
        changes: &changes,
        traceability: registry.traceability().unwrap(),
        available_spec_ids: &KNOWN.iter().map(|id| (*id).to_owned()).collect(),
        unavailable_spec_ids: &BTreeSet::new(),
        caller_search_depth: depth,
    })
    .unwrap()
}

fn run(base: Files, head: Files) -> ImpactReport {
    run_with(verifies_forms(), base, head, None, None)
}

/// A change of the given head lines of one file.
fn head_lines(path: &str, start: usize, end: usize) -> Option<Vec<FileChange>> {
    Some(vec![FileChange {
        path: path.into(),
        base: None,
        head: Some(LineRange { start, end }),
    }])
}

/// `(symbol, id, side)` of every unresolved-id finding.
fn unresolved(report: &ImpactReport) -> Vec<(&str, &str, RevisionSide)> {
    report
        .findings
        .iter()
        .filter_map(|finding| match finding {
            ImpactFinding::UnresolvedId {
                trace_id,
                symbol,
                side,
                ..
            } => Some((symbol.as_str(), trace_id.as_str(), *side)),
            _ => None,
        })
        .collect()
}

fn non_binding(report: &ImpactReport) -> Vec<(&str, &str)> {
    report
        .findings
        .iter()
        .filter_map(|finding| match finding {
            ImpactFinding::NonBindingMarker {
                trace_id, symbol, ..
            } => Some((symbol.as_str(), trace_id.as_str())),
            _ => None,
        })
        .collect()
}

fn unlinked(report: &ImpactReport) -> Vec<&str> {
    report
        .findings
        .iter()
        .filter_map(|finding| match finding {
            ImpactFinding::UnlinkedSymbol { symbol, .. } => Some(symbol.as_str()),
            _ => None,
        })
        .collect()
}

/// The name in every finding about shared test code.
fn shared(report: &ImpactReport) -> Vec<&str> {
    report
        .findings
        .iter()
        .filter_map(|finding| match finding {
            ImpactFinding::SharedTestCodeChanged { symbol, .. } => Some(symbol.as_str()),
            _ => None,
        })
        .collect()
}

/// Every finding except those that only say that shared test code changed.
fn tag_findings(report: &ImpactReport) -> Vec<&ImpactFinding> {
    let is_shared =
        |finding: &&ImpactFinding| matches!(finding, ImpactFinding::SharedTestCodeChanged { .. });
    let findings = report.findings.iter();
    findings.filter(|finding| !is_shared(finding)).collect()
}

fn selected(report: &ImpactReport) -> Vec<(&str, &str)> {
    report
        .selected_tests
        .iter()
        .map(|test| (test.path.as_str(), test.name.as_str()))
        .collect()
}

fn statuses(report: &ImpactReport) -> Vec<(&str, RevisionSide, FileAnalysisStatus)> {
    report
        .changed_files
        .iter()
        .map(|file| (file.path.as_str(), file.side, file.status))
        .collect()
}

/// A test in each covered language, tagged with `ID`.
const TAGGED_TESTS: [(&str, &str, &str); 5] = [
    (
        "tests/checkout.test.ts",
        "rejects an empty order",
        "it(\"rejects an empty order\", () => {\n  trace(\"ID\");\n});\n",
    ),
    (
        "tests/view.test.tsx",
        "renders",
        "describe(\"view\", () => {\n  const show = () => <p>utf-8</p>;\n  it(\"renders\", () => {\n    trace(\"ID\");\n    const twice = (n: number) => n * 2;\n    expect(twice(show())).toBe(2);\n  });\n});\n",
    ),
    (
        "tests/test_checkout.py",
        "test_empty_order",
        "@pytest.mark.trace(\"ID\")\ndef test_empty_order():\n    def fake():\n        return 1\n    assert fake()\n",
    ),
    (
        "tests/test_cart.py",
        "TestCart.test_empty",
        "class TestCart:\n    def make(self):\n        return 1\n\n    @pytest.mark.trace(\"ID\")\n    def test_empty(self):\n        assert self.make()\n",
    ),
    (
        "tests/checkout.rs",
        "rejects_an_empty_order",
        "#[test]\n#[trace(\"ID\")]\nfn rejects_an_empty_order() {}\n",
    ),
];

#[trace("FR-099-AC-3", "FR-099-AC-13", "FR-099-AC-14")]
#[test]
fn added_test_with_an_unknown_requirement_is_a_finding_and_a_valid_tag_is_not() {
    for (path, name, source) in TAGGED_TESTS {
        let wrong = source.replace("ID", "FR-009-AC-1");
        let report = run(&[], &[(path, &wrong)]);
        assert_eq!(
            tag_findings(&report),
            [&ImpactFinding::UnresolvedId {
                path: path.into(),
                trace_id: "FR-009-AC-1".into(),
                symbol: name.into(),
                side: RevisionSide::Head,
            }],
            "{path}"
        );
        assert_eq!(selected(&report), [(path, name)]);
        assert!(!report.selection_complete);

        let valid = source.replace("ID", "FR-001-AC-1");
        let report = run(&[], &[(path, &valid)]);
        assert_eq!(tag_findings(&report), [] as [&ImpactFinding; 0], "{path}");
        assert_eq!(selected(&report), [(path, name)]);
        // Another file can extend a new class.
        let is_class = name.starts_with("TestCart.");
        assert_eq!(report.selection_complete, !is_class, "{path}: {report:?}");
    }
}

#[trace("FR-099-AC-13")]
#[test]
fn a_changed_tag_line_alone_is_checked() {
    // Extraction gives the exported class a span that starts below its decorator.
    let class = "@implementing(\"FR-009-AC-1\")\nexport class Parser {}\n";
    let head = [("src/a.ts", class)];
    let changes = head_lines("src/a.ts", 1, 1);
    let report = run_with(verifies_forms(), &[], &head, changes, None);
    assert_eq!(
        unresolved(&report),
        [("Parser", "FR-009-AC-1", RevisionSide::Head)]
    );
    assert!(report.unmapped_changes.is_empty());

    let source = "@pytest.mark.trace(\"FR-009-AC-1\")\ndef test_a():\n    assert True\n";
    let head = [("tests/test_a.py", source)];
    let report = run_with(
        verifies_forms(),
        &[],
        &head,
        head_lines("tests/test_a.py", 1, 1),
        None,
    );
    assert_eq!(
        unresolved(&report),
        [("test_a", "FR-009-AC-1", RevisionSide::Head)]
    );
    assert_eq!(selected(&report), [("tests/test_a.py", "test_a")]);
    assert!(report.unmapped_changes.is_empty());
}

#[trace("FR-099-AC-13")]
#[test]
fn a_wrong_tag_that_the_change_corrects_or_deletes_is_not_a_finding() {
    for (path, _, source) in TAGGED_TESTS {
        let wrong = source.replace("ID", "FR-009-AC-1");
        let valid = source.replace("ID", "FR-001-AC-1");
        let corrected = run(&[(path, &wrong)], &[(path, &valid)]);
        assert!(tag_findings(&corrected).is_empty(), "{corrected:?}");
        let deleted = run(&[(path, &wrong)], &[]);
        assert!(tag_findings(&deleted).is_empty(), "{deleted:?}");
        assert_eq!(selected(&deleted), []);
    }
    let computed =
        "describe(\"suite\", () => {\n  it(title, () => {\n    trace(\"ID\");\n  });\n});\n";
    let (wrong, valid) = (
        computed.replace("ID", "FR-009-AC-1"),
        computed.replace("ID", "FR-001-AC-1"),
    );
    let path = "tests/a.test.ts";
    assert_eq!(unresolved(&run(&[(path, &wrong)], &[(path, &valid)])), []);
}

#[trace("FR-099-AC-13")]
#[test]
fn implements_tag_with_an_unknown_requirement_is_a_finding() {
    let sources = [
        (
            "src/a.py",
            "load",
            "@implements(\"ID\")\ndef load():\n    return 1\n",
        ),
        (
            "src/a.ts",
            "load",
            "export const load = implementing(\"ID\")(() => 1);\n",
        ),
        (
            "src/b.ts",
            "Parser",
            "@implementing(\"ID\")\nexport class Parser {}\n",
        ),
    ];
    for (path, name, source) in sources {
        let wrong = source.replace("ID", "FR-009-AC-1");
        let report = run(&[], &[(path, &wrong)]);
        assert_eq!(
            unresolved(&report),
            [(name, "FR-009-AC-1", RevisionSide::Head)],
            "{path}"
        );
        assert_eq!(report.findings.len(), 1, "{:?}", report.findings);
        let valid = source.replace("ID", "FR-001-AC-1");
        assert_eq!(run(&[], &[(path, &valid)]).findings, [], "{path}");
    }
}

#[trace("FR-099-AC-4", "FR-099-AC-5", "FR-099-AC-11", "FR-099-AC-12")]
#[test]
fn an_id_connects_code_and_tests_across_languages() {
    let tests: Files = &[
        ("src/twin.py", "@implements(\"FR-001-AC-1\")\ndef twin():\n    return 1\n"),
        ("tests/a.rs", "#[test]\n#[trace(\"FR-001-AC-1\")]\nfn in_rust() {}\n"),
        ("tests/a.test.ts", "it(\"in ts\", () => { trace(\"FR-001-AC-1\"); });\nit(\"other\", () => { trace(\"FR-001-AC-2\"); });\n"),
        ("tests/test_a.py", "@pytest.mark.trace(\"FR-001-AC-1\")\ndef test_in_python():\n    pass\n"),
    ];
    let every_test = [
        ("tests/a.rs", "in_rust"),
        ("tests/a.test.ts", "in ts"),
        ("tests/test_a.py", "test_in_python"),
    ];
    let changed = [
        (
            "src/load.ts",
            "export const load = implementing(\"FR-001-AC-1\")(() => V);\n",
        ),
        (
            "src/load.py",
            "@implements(\"FR-001-AC-1\")\ndef load():\n    return V\n",
        ),
        (
            "src/load.rs",
            "#[implements(\"FR-001-AC-1\")]\nfn load() -> u8 { V }\n",
        ),
    ];
    for (path, source) in changed {
        let (before, after) = (source.replace('V', "1"), source.replace('V', "2"));
        let base = [tests, &[(path, before.as_str())]].concat();
        let head = [tests, &[(path, after.as_str())]].concat();
        let report = run(&base, &head);
        assert_eq!(selected(&report), every_test, "{path}");
        let sides: Vec<_> = report
            .changed_symbols
            .iter()
            .map(|s| (s.name.as_str(), s.side))
            .collect();
        assert_eq!(
            sides,
            [("load", RevisionSide::Base), ("load", RevisionSide::Head)]
        );
        assert!(report
            .selected_tests
            .iter()
            .all(|test| !test.reasons.is_empty()));
        assert!(report
            .related_implementations
            .iter()
            .all(|related| related.path == "src/twin.py" && related.name == "twin"));
        assert!(!report.related_implementations.is_empty());
        assert!(report.selection_complete, "{:?}", report.findings);
        assert_eq!(
            serde_json::to_vec(&report).unwrap(),
            serde_json::to_vec(&run(&base, &head)).unwrap()
        );
    }
}

#[trace("FR-099-AC-1", "FR-099-AC-4", "FR-099-AC-12")]
#[test]
fn a_move_to_another_language_reports_both_files() {
    let test = (
        "tests/a.test.ts",
        "it(\"loads\", () => { trace(\"FR-001-AC-1\"); });\n",
    );
    let report = run(
        &[
            test,
            (
                "src/load.py",
                "@implements(\"FR-001-AC-1\")\ndef load():\n    return 1\n",
            ),
        ],
        &[
            test,
            ("src/load.ts", "export function load() {\n  return 1;\n}\n"),
        ],
    );
    assert_eq!(
        statuses(&report),
        [
            (
                "src/load.py",
                RevisionSide::Base,
                FileAnalysisStatus::Analyzed
            ),
            (
                "src/load.ts",
                RevisionSide::Head,
                FileAnalysisStatus::Analyzed
            ),
        ]
    );
    assert_eq!(selected(&report), [("tests/a.test.ts", "loads")]);
    assert_eq!(unlinked(&report), ["load"]);
}

#[trace("FR-099-AC-2", "FR-099-AC-12")]
#[test]
fn a_line_outside_every_declaration_is_unmapped_and_the_file_is_no_symbol() {
    for (path, source) in [
        (
            "src/a.ts",
            "import { x } from \"./x\";\n\nexport function load() {}\n",
        ),
        ("src/a.py", "import x\n\ndef load():\n    pass\n"),
    ] {
        let report = run_with(
            verifies_forms(),
            &[],
            &[(path, source)],
            head_lines(path, 1, 1),
            None,
        );
        assert!(report.changed_symbols.is_empty(), "{path}");
        assert_eq!(report.unmapped_changes.len(), 1);
        assert_eq!(
            report.unmapped_changes[0].lines,
            LineRange { start: 1, end: 1 }
        );
        assert_eq!(report.findings, []);
        assert!(!report.selection_complete);
    }
}

#[trace("FR-099-AC-7", "FR-099-AC-14")]
#[test]
fn unlinked_production_code_is_reported_without_noise_from_encodings() {
    let report = run(
        &[],
        &[
            (
                "src/a.py",
                "def load(path):\n    return open(path, encoding=\"utf-8\")\n",
            ),
            (
                "src/a.ts",
                "export function save() {\n  return \"UTF-8\";\n}\n",
            ),
        ],
    );
    assert_eq!(unlinked(&report), ["load", "save"]);
    assert_eq!(report.findings.len(), 2, "{:?}", report.findings);
}

/// An id that a test passes as data is no tag, whatever the call is named.
#[trace("FR-051-AC-76", "FR-099-AC-23")]
#[test]
fn an_id_passed_as_data_to_a_call_in_a_test_is_no_finding() {
    for call in ["load(\"SKU-42\")", "api.load(\"SKU-42\")"] {
        let source = format!("it(\"loads\", () => {{\n  {call};\n}});\n");
        let empty = "it(\"loads\", () => {\n});\n";
        let report = run(
            &[("t/c.test.ts", empty)],
            &[("t/c.test.ts", source.as_str())],
        );
        assert_eq!(unresolved(&report), [], "{call}: {:?}", report.findings);
    }
}

#[trace("FR-099-AC-7", "FR-099-AC-14")]
#[test]
fn marker_syntax_that_does_not_bind_is_a_finding() {
    let cases = [
        // A name the declared form does not read, over several lines.
        ("src/a.py", "load", "@lib.implements(\n    \"ID\",\n)\ndef load():\n    pass\n"),
        ("src/a.ts", "Parser.parse", "@implementing(\"FR-001-AC-2\")\nclass Parser {\n  @lib.implementing(\"ID\")\n  parse() {}\n}\n"),
        // Single quotes: the declared form reads double-quoted ids only.
        ("src/b.ts", "load", "export const load = implementing('ID')(() => 1);\n"),
        ("tests/a.test.ts", "loads", "it(\"loads\", () => {\n  trace('ID');\n});\n"),
        ("tests/test_a.py", "test_a", "@pytest.mark.trace('ID')\ndef test_a():\n    pass\n"),
        ("tests/a.rs", "loads", "#[test]\n#[cfg_attr(miri, trace(\"ID\"))]\nfn loads() {}\n"),
        // A marker on a suite binds to no test.
        ("tests/test_b.py", "TestB", "@pytest.mark.trace(\"ID\")\nclass TestB:\n    def test_b(self):\n        pass\n"),
    ];
    for (path, name, source) in cases {
        let report = run(&[], &[(path, &source.replace("ID", "FR-001-AC-1"))]);
        assert_eq!(
            non_binding(&report),
            [(name, "FR-001-AC-1")],
            "{path}: {:?}",
            report.findings
        );
        assert_eq!(unresolved(&report), []);
        let report = run(&[], &[(path, &source.replace("ID", "FR-009-AC-1"))]);
        assert_eq!(
            unresolved(&report),
            [(name, "FR-009-AC-1", RevisionSide::Head)],
            "{path}"
        );
        assert_eq!(non_binding(&report), [], "{path}");
    }
}

#[trace("FR-099-AC-13")]
#[test]
fn ids_used_as_data_or_as_a_title_are_not_tags() {
    for (path, source) in [
        ("tests/a.test.ts", "// FR-009-AC-1 was dropped\nit(\"FR-009-AC-1 parses\", () => {\n  trace(\"FR-001-AC-1\");\n  parse(\"FR-009-AC-2\");\n});\n"),
        ("tests/test_a.py", "@pytest.mark.trace(\"FR-001-AC-1\")\ndef test_a():\n    parse(\"FR-009-AC-2\")\n"),
        ("tests/test_b.py", "def test_b():\n    parse(\"FR-009-AC-2\")\n"),
    ] {
        assert_eq!(run(&[], &[(path, source)]).findings, [], "{path}");
    }
}

#[trace("FR-099-AC-13")]
#[test]
fn a_wrong_tag_outside_every_symbol_is_a_finding() {
    let cases = [
        (
            "tests/a.test.ts",
            "tests/a.test",
            "it(title, () => {\n  trace(\"ID\");\n});\n",
        ),
        (
            "tests/b.test.ts",
            "suite",
            "describe(\"suite\", () => {\n  it(title, () => {\n    trace(\"ID\");\n  });\n});\n",
        ),
        (
            "tests/test_a.py",
            "tests.test_a",
            "pytestmark = pytest.mark.trace(\"ID\")\n",
        ),
    ];
    for (path, name, source) in cases {
        let report = run(&[], &[(path, &source.replace("ID", "FR-009-AC-1"))]);
        let found = unresolved(&report);
        assert_eq!(found.len(), 1, "{path}: {:?}", report.findings);
        assert_eq!(found[0].1, "FR-009-AC-1");
        assert!(
            found[0].0 == name || path.ends_with(".py"),
            "{path}: {found:?}"
        );
        assert_eq!(
            unresolved(&run(&[], &[(path, &source.replace("ID", "FR-001-AC-1"))])),
            []
        );
    }
}

#[trace("FR-099-AC-13")]
#[test]
fn a_repeated_title_is_judged_by_its_own_tag() {
    let source = "describe(\"a\", () => {\n  it(\"works\", () => {\n    trace(\"FR-009-AC-1\");\n  });\n});\ndescribe(\"b\", () => {\n  it(\"works\", () => {\n    trace(\"FR-001-AC-1\");\n  });\n});\n";
    let path = "tests/a.test.ts";
    let change = |start, end| {
        let changes = head_lines(path, start, end);
        run_with(verifies_forms(), &[], &[(path, source)], changes, None)
    };
    assert_eq!(unresolved(&change(3, 3)).len(), 1);
    let valid = change(8, 8);
    assert_eq!(valid.findings, []);
    assert!(valid.selection_complete);
}

#[trace("FR-099-AC-3", "FR-099-AC-15")]
#[test]
fn each_language_gets_a_filter_of_its_own_runner() {
    let report = run(
        &[],
        &[
            ("tests/a.rs", "mod unit {\n#[test]\nfn loads() {}\n}\n"),
            ("tests/a.test.ts", "describe(\"cart\", () => {\n  it.each([1])(\"adds (%i) $\", () => {});\n  it(`${title}`, () => {});\n});\n"),
            ("tests/test_a.py", "class TestA:\n    class TestB:\n        def test_c(self):\n            pass\n\ndef outer():\n    def test_nested():\n        pass\n"),
        ],
    );
    let filters: BTreeMap<&str, &TestFilter> = report
        .selected_tests
        .iter()
        .map(|test| (test.name.as_str(), &test.filter))
        .collect();
    assert_eq!(
        filters["unit::loads"],
        &TestFilter::RustTestName("unit::loads".into())
    );
    assert_eq!(
        filters["adds (%i) $"],
        &TestFilter::TitlePattern(r"adds \([\s\S]*\) \$".into())
    );
    assert_eq!(filters["${title}"], &TestFilter::Inexpressible);
    assert_eq!(
        filters["TestA.TestB.test_c"],
        &TestFilter::PytestNodeId("tests/test_a.py::TestA::TestB::test_c".into())
    );
    assert_eq!(filters["test_nested"], &TestFilter::Inexpressible);

    let rows = serde_json::to_value(&report).unwrap()["selected_tests"].clone();
    let row = |name: &str| {
        let rows = rows.as_array().unwrap();
        rows.iter().find(|row| row["name"] == name).unwrap().clone()
    };
    assert_eq!(row("unit::loads")["filter_kind"], "rust_test_name");
    assert_eq!(row("unit::loads")["filter"], "unit::loads");
    assert_eq!(row("adds (%i) $")["filter_kind"], "title_pattern");
    assert_eq!(row("TestA.TestB.test_c")["filter_kind"], "pytest_node_id");
    assert_eq!(row("${title}")["filter_kind"], "inexpressible");
    assert!(row("${title}").get("filter").is_none());
}

#[trace("FR-099-AC-16")]
#[test]
fn callers_of_typescript_and_python_symbols_are_reported_as_not_searched() {
    let head: Files = &[
        ("src/a.py", "def load():\n    pass\n\n@implements(\"FR-001-AC-1\")\ndef caller():\n    load()\n"),
        ("src/a.ts", "export function save() {}\nexport const caller = implementing(\"FR-001-AC-1\")(() => save());\n"),
    ];
    for (path, name) in [("src/a.py", "load"), ("src/a.ts", "save")] {
        let report = run_with(verifies_forms(), &[], head, head_lines(path, 1, 1), Some(3));
        assert_eq!(report.caller_searches.len(), 1, "{path}");
        assert_eq!(report.caller_searches[0].changed_symbol, name);
        assert_eq!(
            report.caller_searches[0].status,
            CallerSearchStatus::LanguageNotSearched
        );
        assert!(report
            .findings
            .contains(&ImpactFinding::CallerSearchIncomplete {
                path: path.into(),
                symbol: name.into(),
            }));
        assert!(!report.selection_complete);
    }
}

#[trace("FR-099-AC-9", "FR-099-AC-16")]
#[test]
fn a_rust_call_does_not_resolve_to_another_language() {
    let head: Files = &[
        ("src/a.py", "def helper():\n    pass\n"),
        (
            "src/lib.rs",
            "fn helper() {}\n#[implements(\"FR-001-AC-1\")]\nfn caller() { helper(); }\n",
        ),
    ];
    let report = run_with(
        verifies_forms(),
        &[],
        head,
        head_lines("src/lib.rs", 1, 1),
        Some(2),
    );
    let search = &report.caller_searches[0];
    assert_eq!(search.status, CallerSearchStatus::Searched);
    assert_eq!(search.linked_callers.len(), 1, "{search:?}");
    assert_eq!(search.linked_callers[0].symbol, "caller");
}

#[trace("FR-099-AC-8", "FR-099-AC-17", "FR-099-AC-26")]
#[test]
fn a_file_that_was_not_analyzed_is_told_apart_from_one_without_findings() {
    use FileAnalysisStatus::{
        Analyzed, PartlyAnalyzed, SourceNotSupplied, UncoveredLanguage, Unreadable,
    };
    let cases: [(&str, Option<&str>, FileAnalysisStatus, Option<&str>); 9] = [
        (
            "src/a.adb",
            Some("procedure A is\nbegin\n   null;\nend A;\n"),
            UncoveredLanguage,
            Some("ada"),
        ),
        ("src/a.py", Some("X = 1\n"), Analyzed, Some("python")),
        (
            "scripts/a.sh",
            Some("echo a\n"),
            UncoveredLanguage,
            Some("shell"),
        ),
        (
            "src/a.js",
            Some("const a = 1;\n"),
            Analyzed,
            Some("typescript"),
        ),
        (
            "src/b.py",
            Some("def broken(:\n    pass\n"),
            Unreadable,
            Some("python"),
        ),
        (
            "src/b.ts",
            Some("export class { ( \n"),
            Unreadable,
            Some("typescript"),
        ),
        (
            "tests/c.test.ts",
            Some("it(\"a\", () => {\n  const x = ;\n});\n"),
            PartlyAnalyzed,
            Some("typescript"),
        ),
        (
            "tests/test_c.py",
            Some("def test_c():\n    x = = 1\n"),
            PartlyAnalyzed,
            Some("python"),
        ),
        ("src/d.ts", None, SourceNotSupplied, Some("typescript")),
    ];
    for (path, source, status, language) in cases {
        let head: Vec<(&str, &str)> = source.iter().map(|text| (path, *text)).collect();
        let change = FileChange {
            path: path.into(),
            base: None,
            head: source.map(|text| LineRange {
                start: 1,
                end: text.lines().count(),
            }),
        };
        let report = run_with(verifies_forms(), &[], &head, Some(vec![change]), None);
        let file = report
            .changed_files
            .iter()
            .find(|file| file.side == RevisionSide::Head)
            .unwrap();
        assert_eq!(
            (file.status, file.language.as_deref()),
            (status, language),
            "{path}"
        );
        assert_eq!(
            report.findings.is_empty(),
            status == Analyzed,
            "{path}: {:?}",
            report.findings
        );
        assert!(!report.selection_complete);
    }
}

#[trace("FR-099-AC-17")]
#[test]
fn a_change_without_lines_still_has_a_status() {
    let files: Files = &[("src/a.py", "X = 1\n")];
    let change = FileChange {
        path: "src/a.py".into(),
        base: None,
        head: None,
    };
    let report = run_with(verifies_forms(), files, files, Some(vec![change]), None);
    assert_eq!(
        statuses(&report),
        [
            ("src/a.py", RevisionSide::Base, FileAnalysisStatus::Analyzed),
            ("src/a.py", RevisionSide::Head, FileAnalysisStatus::Analyzed),
        ]
    );
    assert!(report.selection_complete);
}

#[trace("FR-099-AC-8", "FR-099-AC-17")]
#[test]
fn tags_of_a_language_without_a_declared_form_are_reported_as_unread() {
    let markers = verifies_forms()
        .into_iter()
        .filter(|form| form["language"] != "typescript")
        .collect();
    let source = "it(\"a\", () => {\n  trace(\"FR-001-AC-1\");\n});\n";
    let report = run_with(markers, &[], &[("tests/a.test.ts", source)], None, None);
    assert_eq!(report.changed_files[0].status, FileAnalysisStatus::Analyzed);
    assert_eq!(report.changed_files[0].unread_tags, [TagRelation::Verifies]);
    assert!(report.findings.contains(&ImpactFinding::UnreadTags {
        path: "tests/a.test.ts".into(),
        side: RevisionSide::Head,
        relation: TagRelation::Verifies,
    }));
    assert!(!report.selection_complete);
}

#[trace("FR-099-AC-12", "FR-099-AC-18")]
#[test]
fn a_caller_can_ask_which_files_are_covered() {
    assert_eq!(covered_language("a.sh"), None);
    assert_eq!(covered_language("a.js"), Some(SourceLanguage::Typescript));
    assert_eq!(covered_language("a.h"), Some(SourceLanguage::C));
    assert_eq!(covered_language("a.tsx"), Some(SourceLanguage::Typescript));
}

/// A change of only the base-side lines `start..=end`, as a deletion gives.
fn deleted_lines(path: &str, start: usize, end: usize) -> Option<Vec<FileChange>> {
    Some(vec![FileChange {
        path: path.into(),
        base: Some(LineRange { start, end }),
        head: None,
    }])
}

#[trace("FR-099-AC-3")]
#[test]
fn a_test_that_only_loses_lines_is_selected() {
    let path = "tests/test_a.py";
    let head = "def test_total():\n    assert a()\n";
    for (base, line) in [
        ("def test_total():\n    assert a()\n    assert b()\n", 3),
        (
            "@pytest.mark.trace(\"FR-001-AC-1\")\ndef test_total():\n    assert a()\n",
            1,
        ),
    ] {
        let report = run_with(
            verifies_forms(),
            &[(path, base)],
            &[(path, head)],
            deleted_lines(path, line, line),
            None,
        );
        assert_eq!(selected(&report), [(path, "test_total")]);
        assert!(report.selection_complete, "{report:?}");
    }
}

#[trace("FR-099-AC-7", "FR-099-AC-25")]
#[test]
fn a_symbol_that_loses_its_link_by_deletion_is_unlinked() {
    let base = "@implements(\"FR-001-AC-1\")\ndef load():\n    x = 1\n    return 1\n";
    let deleted = |head: &str, line| {
        let path = "src/a.py";
        run_with(
            verifies_forms(),
            &[(path, base)],
            &[(path, head)],
            deleted_lines(path, line, line),
            Some(1),
        )
    };
    let without_tag = deleted("def load():\n    x = 1\n    return 1\n", 1);
    assert_eq!(unlinked(&without_tag), ["load"]);
    assert_eq!(without_tag.caller_searches.len(), 1);
    let with_tag = deleted(
        "@implements(\"FR-001-AC-1\")\ndef load():\n    return 1\n",
        3,
    );
    assert_eq!(with_tag.findings, []);
    assert_eq!(with_tag.caller_searches, []);
}

#[trace("FR-099-AC-25")]
#[test]
fn a_change_of_shared_test_code_selects_the_tests_that_run_it() {
    let typescript = "describe(\"cart\", () => {\n  beforeEach(() => reset());\n\n  it(\"adds\", () => { trace(\"FR-001-AC-1\"); });\n  it(\"drops\", () => {});\n});\nit(\"other\", () => {});\n";
    let python = "class TestCart:\n    def setup_method(self):\n        self.n = 0\n\n    def test_adds(self):\n        assert not self.n\n\ndef test_other():\n    pass\n";
    let cases = [
        ("t/a.test.ts", typescript, vec!["adds", "drops"], "cart"),
        (
            "t/test_a.py",
            python,
            vec!["TestCart.test_adds"],
            "TestCart",
        ),
    ];
    for (path, source, tests, suite) in cases {
        let change = |line| {
            let changes = head_lines(path, line, line);
            run_with(verifies_forms(), &[], &[(path, source)], changes, None)
        };
        let report = change(2);
        let names: Vec<&str> = selected(&report).iter().map(|test| test.1).collect();
        assert_eq!(names, tests, "{path}");
        assert!(report.selected_tests[0]
            .reasons
            .contains(&ImpactReason::SharedTestCode {
                changed_path: path.into(),
                changed_lines: LineRange { start: 2, end: 2 },
                shared_symbol: suite.into(),
            }));
        // A `describe` block shows its tests; a class can be extended elsewhere.
        let is_closed = path.ends_with(".ts");
        assert_eq!(shared(&report).is_empty(), is_closed);
        assert_eq!(report.selection_complete, is_closed, "{path}: {report:?}");
    }

    // A blank line changes no test, and a line of one test is that test's alone.
    let blank = run_with(
        verifies_forms(),
        &[],
        &[("t/a.test.ts", typescript)],
        head_lines("t/a.test.ts", 3, 3),
        None,
    );
    assert_eq!(selected(&blank), []);
    assert!(blank.selection_complete, "{blank:?}");
    let one = run_with(
        verifies_forms(),
        &[],
        &[("t/a.test.ts", typescript)],
        head_lines("t/a.test.ts", 5, 5),
        None,
    );
    assert_eq!(selected(&one), [("t/a.test.ts", "drops")]);
}

#[trace("FR-099-AC-25")]
#[test]
fn a_change_of_a_base_suite_selects_the_tests_of_each_derived_suite() {
    let head: Files = &[
        (
            "t/test_a.py",
            "class TestBase:\n    def setup_method(self):\n        self.n = 0\n\n    def test_a(self):\n        pass\n",
        ),
        (
            "t/test_b.py",
            "class TestDerived(TestBase):\n    def test_b(self):\n        pass\n\nclass TestOther:\n    def test_c(self):\n        pass\n",
        ),
    ];
    let changes = head_lines("t/test_a.py", 3, 3);
    let report = run_with(verifies_forms(), &[], head, changes, None);
    assert_eq!(
        selected(&report),
        [
            ("t/test_a.py", "TestBase.test_a"),
            ("t/test_b.py", "TestDerived.test_b")
        ]
    );
    assert_eq!(shared(&report), ["TestBase"]);
    assert!(!report.selection_complete);
}

#[trace("FR-099-AC-25")]
#[test]
fn a_change_in_a_test_with_a_computed_title_leaves_the_selection_open() {
    let test = "it(title, () => {\n  trace(\"FR-001-AC-1\");\n});\n";
    let path = "t/b.test.ts";
    assert_eq!(open_after(path, 2, test), [LineRange { start: 2, end: 2 }]);
    let source = format!("describe(\"cart\", () => {{\n{test}  it(\"adds\", () => {{}});\n}});\n");
    let changes = head_lines(path, 3, 3);
    let report = run_with(verifies_forms(), &[], &[(path, &source)], changes, None);
    assert_eq!(shared(&report), ["cart"]);
    assert!(!report.selection_complete);
}

#[trace("FR-099-AC-17")]
#[test]
fn a_side_that_the_caller_did_not_supply_is_reported() {
    use FileAnalysisStatus::{Analyzed, SourceNotSupplied};
    use RevisionSide::{Base, Head};
    let path = "src/a.py";
    let change = || {
        Some(vec![FileChange {
            path: path.into(),
            base: None,
            head: None,
        }])
    };
    let report = run_with(verifies_forms(), &[(path, "X = 1\n")], &[], change(), None);
    assert_eq!(
        statuses(&report),
        [(path, Base, Analyzed), (path, Head, SourceNotSupplied)]
    );
    assert!(!report.selection_complete);
    // The deletion of an empty file has no lines either.
    let report = run_with(verifies_forms(), &[(path, "")], &[], change(), None);
    assert_eq!(statuses(&report), [(path, Base, Analyzed)]);
    assert!(report.selection_complete, "{report:?}");
}

/// Change Rust code that implements `FR-001-AC-1` beside an unchanged file.
fn run_beside(markers: Vec<Value>, path: &str, source: &str) -> ImpactReport {
    let code =
        |value: u8| format!("#[implements(\"FR-001-AC-1\")]\nfn load() -> u8 {{ {value} }}\n");
    let (before, after) = (code(1), code(2));
    run_with(
        markers,
        &[("src/a.rs", &before), (path, source)],
        &[("src/a.rs", &after), (path, source)],
        None,
        None,
    )
}

/// `(symbol, line)` of every test tag that was not read.
fn unread_test_tags(report: &ImpactReport) -> Vec<(&str, usize)> {
    report
        .findings
        .iter()
        .filter_map(|finding| match finding {
            ImpactFinding::UnreadTestTag { symbol, line, .. } => Some((symbol.as_str(), *line)),
            _ => None,
        })
        .collect()
}

#[trace("FR-099-AC-25", "FR-099-AC-23")]
#[test]
fn an_unread_tag_of_a_looked_up_id_in_an_unchanged_file_is_a_finding() {
    let cases = [
        ("t/a.test.ts", 2, "it(title, () => {\n  trace(\"FR-001-AC-1\");\n});\n"),
        ("t/b.test.ts", 2, "it(\"a\", () => {\n  trace('FR-001-AC-1');\n});\n"),
        ("t/test_a.py", 1, "@pytest.mark.trace(\"FR-001-AC-1\")\nclass TestA:\n    def test_a(self):\n        pass\n"),
        ("t/test_b.py", 1, "pytestmark = pytest.mark.trace(\"FR-001-AC-1\")\n\ndef test_b():\n    pass\n"),
        ("t/a.rs", 2, "#[test]\n#[cfg_attr(miri, trace(\"FR-001-AC-1\"))]\nfn loads() {}\n"),
    ];
    for (path, line, source) in cases {
        let report = run_beside(verifies_forms(), path, source);
        let lines: Vec<usize> = unread_test_tags(&report).iter().map(|tag| tag.1).collect();
        assert_eq!(lines, [line], "{path}: {:?}", report.findings);
        assert!(!report.selection_complete);
        // The same tag of an id that nothing looks up says nothing here.
        let other = source.replace("FR-001-AC-1", "FR-001-AC-2");
        let report = run_beside(verifies_forms(), path, &other);
        assert_eq!(report.findings, [], "{path}");
        assert!(report.selection_complete);
    }
}

#[trace("FR-099-AC-23")]
#[test]
fn prose_titles_and_read_tags_are_no_unread_tags() {
    for (path, source) in [
        ("t/a.test.ts", "// FR-001-AC-1\ndescribe(\"FR-001-AC-1\", () => {\n  it(\"FR-001-AC-1 adds\", () => {\n    trace(\"FR-001-AC-1\");\n  });\n});\n"),
        ("t/test_a.py", "\"\"\"Tests of FR-001-AC-1.\"\"\"\n\nclass TestA:\n    \"\"\"FR-001-AC-1\n\n    More of FR-001-AC-1.\n    \"\"\"\n\n    @pytest.mark.trace(\"FR-001-AC-1\")\n    def test_a(self):\n        pass\n"),
        ("t/a.rs", "// FR-001-AC-1\n#[test]\n#[trace(\"FR-001-AC-1\")]\nfn loads() { parse(\"FR-001-AC-1\"); }\n"),
        ("src/b.ts", "export function text() {\n  return \"FR-001-AC-1\";\n}\n"),
    ] {
        let report = run_beside(verifies_forms(), path, source);
        assert_eq!(report.findings, [], "{path}");
        assert!(report.selection_complete, "{path}");
    }
}

#[trace("FR-099-AC-8", "FR-099-AC-23")]
#[test]
fn a_language_whose_test_tags_cannot_be_read_makes_the_selection_incomplete() {
    let without = |language: &str| {
        let mut forms = verifies_forms();
        forms.retain(|form| form["language"] != language);
        forms
    };
    let test = "def test_a():\n    pass\n";
    let report = run_beside(without("python"), "t/test_a.py", test);
    assert_eq!(
        report.findings,
        [ImpactFinding::UnreadLanguageTags {
            language: "python".into(),
            relation: TagRelation::Verifies,
        }]
    );
    assert!(!report.selection_complete);
    // A tree without a test of the language loses nothing.
    let code = run_beside(without("python"), "src/b.py", "def load():\n    pass\n");
    assert_eq!(code.findings, []);
}

#[trace("FR-099-AC-23")]
#[test]
fn an_uncovered_file_that_names_a_looked_up_id_is_reported_once() {
    // No list of languages that hold tests can be complete.
    for path in [
        "t/a.sh",
        "t/a.bash",
        "t/a.zsh",
        "t/run-tests",
        "t/cart_test.rb",
        "t/CartTest.kt",
        "t/CartTests.vb",
        "t/a.c++",
        "T/A.CPP",
        "t/a.unknown",
        "t/limits.mod",
        "t/plant.go.mod",
    ] {
        let named = "#!/bin/bash\n# FR-001-AC-1\nfr_001_ac_1() { true; }\n";
        let report = run_beside(verifies_forms(), path, named);
        let unsupported = ImpactFinding::UnsupportedSource { path: path.into() };
        assert_eq!(report.findings, [unsupported]);
        assert!(!report.selection_complete);
        let other = run_beside(verifies_forms(), path, "# FR-001-AC-10\n");
        assert_eq!(other.findings, [], "{path}");
    }
    // A document or data names an id and tests nothing.
    for path in ["spec/FR-001.md", "README.MD", "matrix.json", "rules/a.qsl"] {
        let report = run_beside(verifies_forms(), path, "FR-001-AC-1\n");
        assert!(report.selection_complete, "{path}: {report:?}");
    }
}

#[trace("FR-099-AC-13")]
#[test]
fn a_wrong_typescript_tag_beside_a_valid_one_is_a_finding() {
    let path = "t/a.test.ts";
    let source = "it(\"adds\", () => {\n  trace(\"FR-001-AC-1\");\n  trace('FR-009-AC-1');\n  parse('FR-009-AC-2');\n});\n";
    let report = run(&[], &[(path, source)]);
    assert_eq!(
        unresolved(&report),
        [("adds", "FR-009-AC-1", RevisionSide::Head)]
    );
    assert_eq!(report.findings.len(), 1);
}

#[trace("FR-099-AC-13", "FR-099-AC-25")]
#[test]
fn a_range_in_a_changed_tag_binds_nothing_and_is_a_finding() {
    let path = "t/test_a.py";
    let source = "@pytest.mark.trace(\"FR-001-AC-1..2\")\ndef test_a():\n    pass\n";
    let report = run(&[], &[(path, source)]);
    assert!(non_binding(&report).contains(&("test_a", "FR-001-AC-1..2")));
    assert!(!report.selection_complete);
}

#[trace("FR-099-AC-7", "FR-099-AC-11")]
#[test]
fn a_file_with_thousands_of_symbols_gives_one_finding_for_each() {
    let count = 2_000;
    let source: String = (0..count)
        .map(|at| format!("def f{at}():\n    # FR-009-AC-1\n    pass\n\n"))
        .collect();
    let report = run(&[], &[("src/a.py", &source)]);
    assert_eq!(unlinked(&report).len(), count);
    assert_eq!(unresolved(&report).len(), count);
}

#[trace("FR-077-AC-2")]
#[test]
fn a_tag_that_a_class_or_a_suite_claims_is_not_a_mention_of_the_file_too() {
    let dir = tempfile::tempdir().unwrap();
    let registry = registry(dir.path(), verifies_forms());
    let owners = |source: &str| {
        let extraction = extract_file("src/a.ts", SourceLanguage::Typescript, source);
        let graph = bind(&extraction, registry.traceability().unwrap());
        let query = Query::Id("FR-001-AC-1".into());
        let found = search(&graph, &extraction, &query).unwrap();
        let citations: Vec<Option<String>> =
            found.citations.into_iter().map(|c| c.symbol).collect();
        (found.implements.len(), citations)
    };
    let class = "@implementing(\"FR-001-AC-1\")\nexport class Parser {}\n";
    assert_eq!(owners(class), (1, vec![]));
    let suite = "describe(\"cart\", () => {}); // FR-001-AC-1\n";
    assert_eq!(owners(suite), (0, vec![Some("cart".into())]));
}

#[trace("FR-099-AC-25")]
#[test]
fn a_block_that_could_hold_an_unread_test_leaves_the_selection_open() {
    // The changed line is the hook on line 2 or, where there is none, that line.
    let cases = [
        // Closed: every member is a read test, a hook, a declaration or a closed block.
        ("  beforeEach(() => reset());\n  const row = { a: 1 };\n  const make = () => cart();\n  // A comment.\n  it(\"adds\", async () => { await make(); });\n  it.each([1, 2])(\"adds %i\", () => {});\n  describe(\"rows\", () => {\n    it(\"drops\", () => {});\n  });\n", true),
        // Computed title, unknown runner name, loop, call of a helper.
        ("  beforeEach(() => reset());\n  it(\"adds\", () => {});\n  it(title, () => {});\n", false),
        ("  beforeEach(() => reset());\n  it(\"adds\", () => {});\n  fit(\"drops\", () => {});\n", false),
        ("  beforeEach(() => reset());\n  it(\"adds\", () => {});\n  for (const row of rows) it(row, () => {});\n", false),
        ("  beforeEach(() => reset());\n  it(\"adds\", () => {});\n  contract(\"drops\");\n", false),
        ("  beforeEach(() => reset());\n  const names = contract();\n  it(\"adds\", () => {});\n", false),
        ("  beforeEach(contract());\n  it(\"adds\", () => {});\n", false),
        // The open block is a member.
        ("  beforeEach(() => reset());\n  it(\"adds\", () => {});\n  describe(\"rows\", () => {\n    it(title, () => {});\n  });\n", false),
        ("  beforeEach(() => reset());\n  it(\"adds\", () => {});\n  describe(\"rows\", contract);\n", false),
        // The only change is in the open block.
        ("  describe(\"rows\", () => { beforeEach(() => reset());\n    contract(); });\n  it(\"adds\", () => {});\n", false),
        // A read test on the same line.
        ("  it(\"adds\", () => {}); it(title, () => {});\n", false),
    ];
    let path = "t/a.test.ts";
    let run_line_2 = |source: &str| {
        let changes = head_lines(path, 2, 2);
        run_with(verifies_forms(), &[], &[(path, source)], changes, None)
    };
    for (members, is_complete) in cases {
        let source = format!("describe(\"cart\", () => {{\n{members}}});\n");
        let report = run_line_2(&source);
        assert_eq!(report.selection_complete, is_complete, "{members}");
        assert_eq!(shared(&report).is_empty(), is_complete, "{members}");
        // Code around the block decides whether and where it runs.
        for outer in ["for (const mode of modes) ", "export default "] {
            let report = run_line_2(&format!("{outer}{source}"));
            assert!(!report.selection_complete, "{outer}{members}");
        }
    }
}

#[trace("FR-099-AC-25")]
#[test]
fn a_hook_of_a_nested_suite_without_a_read_test_is_open() {
    let source = "describe(\"cart\", () => {\n  it(\"adds\", () => {});\n  describe(\"rows\", () => {\n    beforeEach(() => reset());\n    for (const row of rows) it(row.name, () => check(row));\n  });\n});\n";
    let path = "t/a.test.ts";
    let changes = head_lines(path, 4, 4);
    let report = run_with(verifies_forms(), &[], &[(path, source)], changes, None);
    assert_eq!(shared(&report), ["rows"]);
    assert!(!report.selection_complete);
}

#[trace("FR-099-AC-25")]
#[test]
fn a_change_of_a_python_class_that_runs_inherited_tests_is_open() {
    let source = "class TestBase:\n    def test_a(self):\n        pass\n\nclass TestFast(TestBase):\n    size = 1\n\n    def test_b(self):\n        pass\n";
    let path = "t/test_a.py";
    let change = |line| {
        let changes = head_lines(path, line, line);
        run_with(verifies_forms(), &[], &[(path, source)], changes, None)
    };
    assert_eq!(shared(&change(6)), ["TestFast"]);
    // TestFast runs test_a too.
    let inherited = change(3);
    assert_eq!(selected(&inherited), [(path, "TestBase.test_a")]);
    assert_eq!(shared(&inherited), ["TestBase.test_a"]);
    // Nothing extends TestFast.
    assert!(change(9).selection_complete);
}

#[trace("FR-099-AC-25")]
#[test]
fn an_edit_in_the_body_of_a_test_or_a_linked_function_gives_a_complete_selection() {
    for (path, line, source, test) in [
        ("t/a.rs", 3, "#[test]\nfn adds() {\n    check(1);\n}\n", "adds"),
        ("t/a.test.ts", 4, "describe(\"cart\", () => {\n  beforeEach(contract());\n  it(\"adds\", () => {\n    check(1);\n  });\n  it(title, () => {});\n});\n", "adds"),
        ("t/test_a.py", 6, "class TestCart:\n    def setup_method(self):\n        self.n = 0\n\n    def test_adds(self):\n        check(1)\n", "TestCart.test_adds"),
        ("t/test_b.py", 2, "def test_adds():\n    check(1)\n", "test_adds"),
    ] {
        let report = run_with(
            verifies_forms(),
            &[],
            &[(path, source)],
            head_lines(path, line, line),
            None,
        );
        assert_eq!(selected(&report), [(path, test)]);
        assert!(report.selection_complete, "{path}: {report:?}");
    }
    // `run_beside` edits a linked function.
    let test = "@pytest.mark.trace(\"FR-001-AC-1\")\ndef test_loads():\n    pass\n";
    let report = run_beside(verifies_forms(), "t/test_a.py", test);
    assert_eq!(selected(&report), [("t/test_a.py", "test_loads")]);
    assert!(report.selection_complete, "{report:?}");
}

#[trace("FR-099-AC-2")]
#[test]
fn a_blank_line_between_declarations_changes_nothing() {
    for (path, start, end, source) in [
        ("src/a.rs", 3, 5, "#[implements(\"FR-001-AC-1\")]\nfn a() {}\n\n#[implements(\"FR-001-AC-1\")]\nfn b() {}\n"),
        ("src/a.ts", 2, 3, "export const a = implementing(\"FR-001-AC-1\")(() => 1);\n\nexport const b = implementing(\"FR-001-AC-1\")(() => 2);\n"),
        ("src/a.py", 4, 9, "@implements(\"FR-001-AC-1\")\ndef a():\n    return 1\n\n  \n@implements(\"FR-001-AC-1\")\ndef b():\n    return 2\n\n"),
    ] {
        let changes = head_lines(path, start, end);
        let report = run_with(verifies_forms(), &[], &[(path, source)], changes, None);
        assert_eq!(report.unmapped_changes, [], "{path}");
        assert!(report.selection_complete, "{path}: {report:?}");
    }
}

/// The head lines without an outcome after a change of `line` alone.
fn open_after(path: &str, line: usize, source: &str) -> Vec<LineRange> {
    let changes = head_lines(path, line, line);
    let report = run_with(verifies_forms(), &[], &[(path, source)], changes, None);
    let open = report.unmapped_changes.into_iter();
    open.map(|change| change.lines).collect()
}

#[trace("FR-099-AC-2")]
#[test]
fn a_blank_line_or_white_space_that_means_something_is_a_change() {
    for (path, line, source) in [
        // In a string.
        ("src/a.rs", 2, "const T: &str = \"a\n\nb\";\n"),
        ("src/b.rs", 2, "const T: &str = r#\"a\n\nb\"#;\n"),
        ("src/a.ts", 2, "const t = `a\n\nb`;\n"),
        ("src/a.py", 2, "T = \"\"\"a\n\nb\"\"\"\n"),
        // It parts a comment from what the comment is about.
        ("src/b.ts", 2, "// The limit.\n\nconst t = 1;\n"),
        ("src/b.py", 2, "# The limit.\n\nT = 1\n"),
        // It ends a continued line.
        ("src/c.py", 2, "T = 1 + \\\n\nU = 2\n"),
        // Only the indentation differs from `b = 2` outside the condition.
        ("src/d.py", 3, "if DEBUG:\n    a = 1\n    b = 2\n"),
    ] {
        let lines = LineRange {
            start: line,
            end: line,
        };
        assert_eq!(open_after(path, line, source), [lines], "{path}");
    }
}

#[trace("FR-099-AC-25")]
#[test]
fn a_line_that_a_test_shares_with_code_that_was_not_read_is_open() {
    let line_1 = [LineRange { start: 1, end: 1 }];
    let line_2 = [LineRange { start: 2, end: 2 }];
    let ts = "t/a.test.ts";
    let shared = "it(\"adds\", () => {}); it(title, () => {});\n";
    assert_eq!(open_after(ts, 1, shared), line_1);
    let around = format!("if (isFast) {{\n{shared}}}\n");
    assert_eq!(open_after(ts, 2, &around), line_2);
    // The end of one test and the start of the next one.
    let end = "it(\"adds\", () => {\n}); it(title, () => {\n});\n";
    assert_eq!(open_after(ts, 2, end), line_2);
    let rust = "#[test] fn adds() {} const LIMIT: u8 = 1;\n";
    assert_eq!(open_after("t/a.rs", 1, rust), line_1);

    for (path, source) in [
        (ts, "it(\"adds\", () => {}); it(\"drops\", () => {});\n"),
        (
            ts,
            "it(\"adds\", () => { reset(); check(); }); // A comment.\n",
        ),
        ("t/a.rs", "#[test] fn adds() {}\n"),
    ] {
        let changes = head_lines(path, 1, 1);
        let report = run_with(verifies_forms(), &[], &[(path, source)], changes, None);
        assert!(report.selection_complete, "{source}: {report:?}");
    }
}

#[trace("FR-051-AC-94")]
#[test]
fn a_changed_jsx_file_is_read_with_the_grammar_that_accepts_jsx() {
    let test = |text: &str| {
        format!("it('renders', () => {{\n  trace('FR-001-AC-1');\n  render(<p>{text}</p>);\n}});\n")
    };
    let (base, head) = (test("one"), test("two"));
    let report = run(
        &[("tests/view.test.js", &base)],
        &[("tests/view.test.js", &head)],
    );
    assert_eq!(
        statuses(&report),
        [
            (
                "tests/view.test.js",
                RevisionSide::Base,
                FileAnalysisStatus::Analyzed
            ),
            (
                "tests/view.test.js",
                RevisionSide::Head,
                FileAnalysisStatus::Analyzed
            ),
        ]
    );
}

#[trace("FR-099-AC-23", "FR-051-AC-95")]
#[test]
fn generated_javascript_opens_a_selection_only_when_changed_or_naming_an_id() {
    let long = format!("const data = '{}';\n", "x".repeat(50_001));
    for (path, text) in [
        ("v/lib.min.js", "var a=1;\n"),
        ("v/bundle.js", long.as_str()),
    ] {
        // The changed function implements an id, so the id is looked up.
        let beside = run_beside(verifies_forms(), path, text);
        assert_eq!(beside.findings, [], "{path}");
        assert!(beside.selection_complete, "{path}: {beside:?}");

        let named = format!("{text}// FR-001-AC-1\n");
        let naming = run_beside(verifies_forms(), path, &named);
        let changed = run(&[(path, text)], &[(path, &named)]);
        for report in [naming, changed] {
            assert!(!report.selection_complete, "{path}: {report:?}");
            assert!(!report.findings.is_empty(), "{path}");
            assert!(
                report.findings.iter().all(|finding| matches!(
                    finding,
                    ImpactFinding::ExtractionUnavailable { path: at, .. } if at == path
                )),
                "{path}: {report:?}"
            );
        }
    }
}
