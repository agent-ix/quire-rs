//! FR-099 for source other than Rust, and for changes that mix covered and
//! uncovered languages. Every test goes through the public `analyze`.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use quire_rs::impact::{
    analyze, CallerSearchStatus, FileAnalysisStatus, FileChange, ImpactFinding, ImpactInput,
    ImpactReport, LineRange, RevisionSide, SourceSnapshot, TagRelation, TestFilter,
};
use quire_rs::Registry;
use serde_json::{json, Value};

mod c_family;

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
            report.findings,
            [ImpactFinding::UnresolvedId {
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
        assert_eq!(report.findings, [], "{path}");
        assert_eq!(selected(&report), [(path, name)]);
        assert!(report.selection_complete, "{path}: {report:?}");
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
        assert_eq!(run(&[(path, &wrong)], &[(path, &valid)]).findings, []);
        let deleted = run(&[(path, &wrong)], &[]);
        assert_eq!(deleted.findings, []);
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
        ("tests/a.rs", "loads", "#[test]\n#[ix_trace_rs::trace(\"ID\")]\nfn loads() {}\n"),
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

#[trace("FR-099-AC-8", "FR-099-AC-17")]
#[test]
fn a_file_that_was_not_analyzed_is_told_apart_from_one_without_findings() {
    use FileAnalysisStatus::{
        Analyzed, PartlyAnalyzed, SourceNotSupplied, UncoveredLanguage, Unreadable,
    };
    let cases: [(&str, Option<&str>, FileAnalysisStatus, Option<&str>); 8] = [
        ("src/a.py", Some("X = 1\n"), Analyzed, Some("python")),
        (
            "scripts/a.sh",
            Some("echo a\n"),
            UncoveredLanguage,
            Some("shell"),
        ),
        ("src/a.js", Some("const a = 1;\n"), UncoveredLanguage, None),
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
