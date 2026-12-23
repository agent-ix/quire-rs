//! Which C and C++ tests are evidence: a tag on a function that is no test is
//! reported, and a test that skips itself is ignored (FR-051-AC-87, AC-88).

use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::coverage::{compute, CoverageMatrixStatus, CoverageReport};
use quire_rs::symbols::trace::{bind, SymbolGraph};
use quire_rs::symbols::{extract_tree, DiagnosticSeverity, SymbolExtraction, SymbolKind};
use quire_rs::{Registry, Spec};
use serde_json::json;

const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Lamp\n---\n\n\
    ## Acceptance Criteria\n\n\
    | ID | Criteria | Verification |\n|---|---|---|\n\
    | FR-001-AC-1 | The lamp goes on. | Test (TC-001) |\n\
    | FR-001-AC-2 | The lamp goes off. | Test (TC-002) |\n";

const MATRIX: &str = "---\nid: TM-001\ntype: TestMatrix\ntitle: Tests\n---\n\n\
    ## Test Cases\n\n| ID | Traces To | Type | Status |\n|---|---|---|---|\n\
    | TC-001 | FR-001-AC-1 | Unit | 🚧 |\n| TC-002 | FR-001-AC-2 | Unit | 🚧 |\n";

struct Run {
    extraction: SymbolExtraction,
    graph: SymbolGraph,
    report: CoverageReport,
}

impl Run {
    /// Read `files` as a repository whose module declares `trace:` and
    /// `implements:` comments for C and C++.
    fn over(files: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().expect("fixture root");
        let documents = [("spec/FR-001.md", SPEC), ("spec/tests.md", MATRIX)];
        for (path, text) in documents.iter().chain(files) {
            let path = root.path().join(path);
            fs::create_dir_all(path.parent().expect("a directory")).expect("fixture directory");
            fs::write(path, text).expect("fixture file");
        }
        let module = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/iso-obligations");
        let registry = Registry::load_module(&module).expect("coverage registry");
        let form = |language: &str, word: &str| {
            json!({
                "name": format!("{language}-{word}"), "language": language, "syntax": "comment",
                "pattern": format!(r"//\s*{word}:\s*(FR-[0-9]+-AC-[0-9]+)$")
            })
        };
        let model = serde_json::from_value(json!({"trace_tags": {
            "markers": [form("c", "trace"), form("cpp", "trace")],
            "implements": [form("c", "implements"), form("cpp", "implements")]
        }}))
        .expect("trace model");
        let extraction = extract_tree(&root.path().join("tests"));
        let graph = bind(&extraction, &model);
        let spec = Spec::from_path(&root.path().join("spec"));
        let report = compute(&spec, &registry, &graph, root.path()).expect("coverage report");
        Self {
            extraction,
            graph,
            report,
        }
    }

    /// `(path, line, id)` of every lost tag, the same in both reports.
    fn lost_tags(&self) -> Vec<(String, usize, String)> {
        let lost = self
            .report
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.reason == "uncounted-test")
            .map(|diagnostic| {
                (
                    diagnostic.path.clone().expect("a path"),
                    diagnostic.line.expect("a line"),
                    diagnostic.value.clone().expect("an id"),
                )
            })
            .collect::<Vec<_>>();
        let listed = quire_rs::symbol_table::build(&self.extraction, Some(&self.graph))
            .diagnostics
            .into_iter()
            .filter(|diagnostic| diagnostic.reason.starts_with("uncounted-test: "))
            .collect::<Vec<_>>();
        assert_eq!(listed.len(), lost.len());
        for (row, (path, line, id)) in listed.iter().zip(&lost) {
            assert_eq!(
                (&row.path, row.severity),
                (path, DiagnosticSeverity::Warning)
            );
            let place = format!("uncounted-test: {path}:{line} ");
            assert!(row.reason.starts_with(&place), "{}", row.reason);
            assert!(row.reason.contains(id.as_str()), "{}", row.reason);
            assert!(
                row.reason.contains("this tag backs nothing"),
                "{}",
                row.reason
            );
        }
        lost
    }

    fn status(&self, id: &str) -> CoverageMatrixStatus {
        self.report
            .coverage_matrix
            .iter()
            .flat_map(|requirement| &requirement.criteria)
            .find(|criterion| criterion.id == id)
            .unwrap_or_else(|| panic!("coverage row {id} missing"))
            .status
    }
}

fn lost(rows: &[(&str, usize, &str)]) -> Vec<(String, usize, String)> {
    rows.iter()
        .map(|(path, line, id)| ((*path).to_owned(), *line, (*id).to_owned()))
        .collect()
}

#[cfg(feature = "c-symbols")]
const TAGGED: &str = "#include \"unity.h\"\n// trace: FR-001-AC-1\nvoid test_lamp(void) { }\n";

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-62", "FR-051-AC-87")]
#[test]
fn a_tagged_function_in_a_unity_file_that_binds_nothing_is_reported() {
    let main = "int main(void) { UNITY_BEGIN(); RUN_TEST(test_lamp); return UNITY_END(); }\n";
    let generated = format!("#include \"unity.h\"\nextern void test_lamp(void);\n{main}");
    let cases: [(&str, String); 7] = [
        ("no runner in this file", String::new()),
        (
            "RUN_TEST in a helper",
            "static void run(void) { RUN_TEST(test_lamp); }\n\
             int main(void) { UNITY_BEGIN(); run(); return UNITY_END(); }\n"
                .to_owned(),
        ),
        (
            "RUN_TEST under a conditional",
            "int main(void) {\n  UNITY_BEGIN();\n#ifdef SLOW\n  RUN_TEST(test_lamp);\n#endif\n  \
             return UNITY_END();\n}\n"
                .to_owned(),
        ),
        (
            "main under a conditional",
            format!("#ifdef UNIT\n{main}#endif\n"),
        ),
        (
            "UnityBegin and UnityEnd",
            "int main(void) { UnityBegin(\"a.c\"); RUN_TEST(test_lamp); return (UnityEnd()); }\n"
                .to_owned(),
        ),
        (
            "UNITY_BEGIN without UNITY_END",
            "int main(void) { UNITY_BEGIN(); RUN_TEST(test_lamp); return 0; }\n".to_owned(),
        ),
        (
            "another function registered",
            "void test_fan(void) { }\n\
             int main(void) { UNITY_BEGIN(); RUN_TEST(test_fan); return UNITY_END(); }\n"
                .to_owned(),
        ),
    ];
    for (case, runner) in &cases {
        let source = format!("{TAGGED}{runner}");
        let run = Run::over(&[("tests/lamp.c", &source)]);
        assert_eq!(
            run.lost_tags(),
            lost(&[("lamp.c", 2, "FR-001-AC-1")]),
            "{case}"
        );
        assert_eq!(run.status("FR-001-AC-1"), CoverageMatrixStatus::Untagged);
        assert!(run.graph.verifies.is_empty(), "{case}");
    }

    // A generated runner stands in a file of its own.
    let run = Run::over(&[
        ("tests/lamp.c", TAGGED),
        ("tests/lamp_runner.c", generated.as_str()),
    ]);
    assert_eq!(run.lost_tags(), lost(&[("lamp.c", 2, "FR-001-AC-1")]));

    // The accepted form binds, and nothing is reported.
    let counted = format!("{TAGGED}{main}");
    let run = Run::over(&[("tests/lamp.c", &counted)]);
    assert_eq!(run.lost_tags(), lost(&[]));
    assert_eq!(run.status("FR-001-AC-1"), CoverageMatrixStatus::Tagged);
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-87")]
#[test]
fn a_lost_tag_says_nothing_about_a_criterion_that_another_test_backs() {
    let counted = format!(
        "{TAGGED}int main(void) {{ UNITY_BEGIN(); RUN_TEST(test_lamp); return UNITY_END(); }}\n\
         // trace: FR-001-AC-1\nstatic void helper(void) {{ }}\n"
    );
    let run = Run::over(&[("tests/lamp.c", &counted)]);
    assert_eq!(run.lost_tags(), lost(&[("lamp.c", 5, "FR-001-AC-1")]));
    assert_eq!(run.status("FR-001-AC-1"), CoverageMatrixStatus::Tagged);
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-87")]
#[test]
fn a_function_without_a_verifies_tag_is_not_reported() {
    let source = "\
#include \"unity.h\"
void setUp(void) { }
void tearDown(void) { }
// implements: FR-001-AC-1
int lamp(void) { return 1; }
// Helps with FR-001-AC-2.
static void helper(void) { }
// A test that nobody tagged.
void test_unregistered(void) { }
// trace: FR-001-AC-1

void after_a_gap(void) { }
";
    let run = Run::over(&[("tests/lamp.c", source)]);
    assert_eq!(run.lost_tags(), lost(&[]));
    assert_eq!(run.graph.implements.len(), 1);
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-87")]
#[test]
fn every_id_on_a_function_that_is_no_test_is_reported() {
    let source = "\
#include \"helpers.h\"
// trace: FR-001-AC-1
// trace: FR-001-AC-2
void test_lamp(void) { }
";
    let run = Run::over(&[("tests/lamp.c", source)]);
    assert_eq!(
        run.lost_tags(),
        lost(&[("lamp.c", 2, "FR-001-AC-1"), ("lamp.c", 3, "FR-001-AC-2")])
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-87")]
#[test]
fn a_tagged_function_in_a_cpp_file_is_reported() {
    let source = "\
#include \"unity.h\"
// trace: FR-001-AC-1
void test_lamp() { }
int main() { UNITY_BEGIN(); RUN_TEST(test_lamp); return UNITY_END(); }
";
    let run = Run::over(&[("tests/lamp.cpp", source)]);
    assert_eq!(run.lost_tags(), lost(&[("lamp.cpp", 2, "FR-001-AC-1")]));

    // A framework macro that does not count keeps its own warning (AC-69).
    let run = Run::over(&[(
        "tests/lamp.cpp",
        "// trace: FR-001-AC-1\nTEST(Lamp, On) { }\n",
    )]);
    assert!(run.graph.uncounted_tags.is_empty());
    assert_eq!(run.extraction.diagnostics.len(), 1);
}

/// Whether the one test in `source` is ignored, checked on the symbol, on its
/// claim and on the criterion.
fn is_ignored(path: &str, source: &str) -> bool {
    let run = Run::over(&[(path, source)]);
    assert!(
        run.extraction.diagnostics.is_empty(),
        "{:#?}",
        run.extraction.diagnostics
    );
    let tests = run
        .extraction
        .symbols
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::TestFunction)
        .collect::<Vec<_>>();
    let [test] = tests.as_slice() else {
        panic!("one test expected in {source}: {tests:#?}");
    };
    assert_eq!(run.graph.verifies.len(), 1, "{source}");
    assert_eq!(run.graph.verifies[0].ignored, test.ignored);
    let expected = if test.ignored {
        CoverageMatrixStatus::TaggedByIgnoredTest
    } else {
        CoverageMatrixStatus::Tagged
    };
    assert_eq!(run.status("FR-001-AC-1"), expected, "{source}");
    test.ignored
}

#[trace("FR-051-AC-62", "FR-051-AC-88")]
#[test]
fn an_unconditional_skip_as_first_statement_is_an_ignored_test() {
    #[cfg(feature = "c-symbols")]
    {
        let unity = |before: &str, body: &str| {
            let source = format!(
                "#include \"unity.h\"\n{before}// trace: FR-001-AC-1\nvoid test_lamp(void) {{\n\
                 {body}\n}}\n\
                 int main(void) {{ UNITY_BEGIN(); RUN_TEST(test_lamp); return UNITY_END(); }}\n"
            );
            is_ignored("tests/lamp.c", &source)
        };
        for body in [
            "TEST_IGNORE();",
            "TEST_IGNORE_MESSAGE(\"later\");",
            "// later\n/* and later */\nTEST_IGNORE();\nTEST_ASSERT_EQUAL(1, lamp());",
        ] {
            assert!(unity("", body), "{body}");
        }
        for body in [
            "",
            "TEST_ASSERT_EQUAL(1, lamp());",
            "if (no_lamp()) TEST_IGNORE();",
            "if (no_lamp()) { TEST_IGNORE(); }",
            "while (busy()) { TEST_IGNORE(); }",
            "#ifdef SLOW\nTEST_IGNORE();\n#endif",
            "{ TEST_IGNORE(); }",
            "int level = 1;\nTEST_IGNORE();",
            "lamp();\nTEST_IGNORE();",
            "skip_it();",
            "GTEST_SKIP();",
        ] {
            assert!(!unity("", body), "{body}");
        }
        assert!(!unity("#define TEST_IGNORE() (void)0\n", "TEST_IGNORE();"));
    }
    #[cfg(feature = "cpp-symbols")]
    {
        let gtest = |head: &str, body: &str| {
            let source =
                format!("#include <gtest/gtest.h>\n// trace: FR-001-AC-1\n{head} {{\n{body}\n}}\n");
            is_ignored("tests/lamp.cpp", &source)
        };
        for head in ["TEST(Lamp, On)", "TEST_F(Lamp, On)", "TEST_P(Lamp, On)"] {
            for body in [
                "GTEST_SKIP();",
                "GTEST_SKIP() << \"later\";",
                "// later\nGTEST_SKIP() << \"lamp \" << 7 << \" later\";\nEXPECT_EQ(1, lamp());",
            ] {
                assert!(gtest(head, body), "{head}: {body}");
            }
        }
        for body in [
            "",
            "EXPECT_EQ(1, lamp());",
            "if (no_lamp()) GTEST_SKIP();",
            "if (no_lamp()) { GTEST_SKIP() << \"later\"; }",
            "#ifdef SLOW\nGTEST_SKIP();\n#endif",
            "{ GTEST_SKIP(); }",
            "lamp();\nGTEST_SKIP();",
            "log() << \"no skip\";",
            "TEST_IGNORE();",
        ] {
            assert!(!gtest("TEST(Lamp, On)", body), "{body}");
        }
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-88")]
#[test]
fn a_skip_call_in_a_cpputest_test_is_no_skip() {
    let source = "#include <CppUTest/TestHarness.h>\n// trace: FR-001-AC-1\n\
                  TEST(Lamp, On) { GTEST_SKIP(); }\n";
    assert!(!is_ignored("tests/lamp.cpp", source));
}
