//! FR-099 for C and C++. Their extractors are opt-in, so the default build runs
//! the tests of a build without them.

use super::*;

#[cfg(not(all(feature = "c-symbols", feature = "cpp-symbols")))]
#[trace("FR-099-AC-17", "FR-099-AC-20")]
#[test]
fn a_file_without_its_extractor_is_not_analyzed() {
    let cases = [
        ("src/a.c", "c", cfg!(feature = "c-symbols")),
        ("src/a.h", "c", cfg!(feature = "c-symbols")),
        ("src/a.cpp", "cpp", cfg!(feature = "cpp-symbols")),
        ("src/a.hpp", "cpp", cfg!(feature = "cpp-symbols")),
    ];
    for (path, language, _) in cases.into_iter().filter(|(_, _, in_build)| !in_build) {
        let source = "// implements: FR-009-AC-1\nint a(void) { return 1; }\n";
        let python = "@pytest.mark.trace(\"FR-009-AC-1\")\ndef test_a():\n    pass\n";
        let report = run(&[], &[(path, source), ("tests/test_a.py", python)]);
        let file = &report.changed_files[0];
        assert_eq!(file.path, path);
        assert_eq!(file.status, FileAnalysisStatus::LanguageNotInBuild);
        assert_eq!(file.language.as_deref(), Some(language));
        assert!(report
            .findings
            .contains(&ImpactFinding::LanguagesUnavailable {
                side: RevisionSide::Head,
                languages: vec![language.into()],
            }));
        assert!(!report.selection_complete);
        assert_eq!(selected(&report), [("tests/test_a.py", "test_a")]);
        assert_eq!(unresolved(&report).len(), 1);
    }
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
mod with_extractors {
    use super::*;

    const GTEST: &str = "#include <gtest/gtest.h>\n";
    const UNITY: &str = "#include \"unity.h\"\nvoid setUp(void) {}\nvoid tearDown(void) {}\n// trace: ID\nvoid test_empty(void) {\n  TEST_ASSERT_TRUE(1);\n}\nint main(void) {\n  UNITY_BEGIN();\n  RUN_TEST(test_empty);\n  return UNITY_END();\n}\n";

    fn status(report: &ImpactReport, path: &str) -> FileAnalysisStatus {
        let mut files = report.changed_files.iter();
        files.find(|file| file.path == path).unwrap().status
    }

    #[trace("FR-051-AC-93")]
    #[test]
    fn a_macro_mark_in_a_class_body_leaves_the_file_analyzed() {
        let source = "class Lamp {\npublic:\nIX_IMPLEMENTS(\"FR-001-AC-1\");\n  void press() { on = 1; }\n  int on;\n};\n";
        let report = run(&[], &[("src/lamp.cpp", source)]);
        assert_eq!(
            status(&report, "src/lamp.cpp"),
            FileAnalysisStatus::Analyzed
        );
        let broken = run(
            &[],
            &[("src/lamp.cpp", &source.replace(";\n  void", "\n  void"))],
        );
        assert_ne!(
            status(&broken, "src/lamp.cpp"),
            FileAnalysisStatus::Analyzed
        );
    }

    #[trace("FR-099-AC-13", "FR-099-AC-18", "FR-099-AC-19")]
    #[test]
    fn a_tag_with_an_unknown_requirement_is_a_finding_and_a_valid_tag_is_not() {
        let plain = format!("{GTEST}namespace cart {{\n// trace: ID\nTEST(Cart, IsEmpty) {{\n  EXPECT_EQ(0, 0);\n}}\n}}\n");
        let fixture = format!("{GTEST}class CartTest : public ::testing::Test {{\n public:\n  void SetUp() {{ count = 0; }}\n  int count;\n}};\n// trace: ID\nTEST_F(CartTest, StartsEmpty) {{\n  EXPECT_EQ(count, 0);\n}}\n");
        let function = "// implements: ID\nint load(void) {\n  return 1;\n}\n";
        let template = "namespace cart {\n// implements: ID\ntemplate <typename T>\nT load(T value) {\n  return value;\n}\n}\n";
        let cases = [
            ("tests/cart.cpp", "Cart.IsEmpty", plain.as_str(), true),
            ("tests/cart.cc", "CartTest.StartsEmpty", &fixture, true),
            ("tests/cart.c", "test_empty", UNITY, true),
            ("src/load.c", "load", function, false),
            ("include/load.h", "load", function, false),
            ("src/load.cxx", "cart.load", template, false),
            ("include/load.hpp", "cart.load", template, false),
        ];
        for (path, name, source, is_test) in cases {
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
            let valid = source.replace("ID", "FR-001-AC-1");
            let report = run(&[], &[(path, &valid)]);
            assert!(tag_findings(&report).is_empty(), "{path}: {report:?}");
            assert_eq!(status(&report, path), FileAnalysisStatus::Analyzed);
            let tests: &[(&str, &str)] = if is_test { &[(path, name)] } else { &[] };
            assert_eq!(selected(&report), tests, "{path}");
        }
    }

    #[trace("FR-099-AC-7", "FR-099-AC-18")]
    #[test]
    fn unlinked_code_is_reported_under_its_name() {
        let report = run(
            &[],
            &[
                ("src/a.c", "int load(void) { return 1; }\n"),
                ("src/b.cpp", "namespace b {\nint save() { return 1; }\n}\n"),
            ],
        );
        assert_eq!(unlinked(&report), ["load", "b.save"]);
        assert_eq!(report.findings.len(), 2, "{:?}", report.findings);
    }

    #[trace("FR-099-AC-18")]
    #[test]
    fn a_cpputest_group_and_its_members_are_test_code() {
        let source = "#include \"CppUTest/TestHarness.h\"\nTEST_GROUP(Cart) {\n  void setup() {}\n};\n// trace: FR-001-AC-1\nTEST(Cart, IsEmpty) {\n  CHECK(true);\n}\n";
        let report = run(&[], &[("tests/cart.cpp", source)]);
        assert_eq!(shared(&report), ["Cart"]);
        assert_eq!(report.findings.len(), 1, "{:?}", report.findings);
        assert_eq!(selected(&report), [("tests/cart.cpp", "Cart.IsEmpty")]);
    }

    #[trace("FR-099-AC-4", "FR-099-AC-12", "FR-099-AC-18")]
    #[test]
    fn a_changed_header_alone_selects_the_tests_of_its_id() {
        let header = "#ifdef __cplusplus\nextern \"C\" {\n#endif\n// implements: FR-001-AC-1\nstatic inline int level(void) { return V; }\n#ifdef __cplusplus\n}\n#endif\n";
        let test = format!("{GTEST}// trace: FR-001-AC-1\nTEST(Lamp, HasLevel) {{}}\n");
        let others = [
            (
                "src/lamp.c",
                "// implements: FR-001-AC-1\nint lamp(void) { return 1; }\n",
            ),
            ("tests/lamp.cpp", test.as_str()),
            (
                "tests/test_lamp.py",
                "@pytest.mark.trace(\"FR-001-AC-1\")\ndef test_lamp():\n    pass\n",
            ),
        ];
        let (before, after) = (header.replace('V', "1"), header.replace('V', "2"));
        let base = [&others[..], &[("include/lamp.h", before.as_str())]].concat();
        let head = [&others[..], &[("include/lamp.h", after.as_str())]].concat();
        let line = Some(LineRange { start: 5, end: 5 });
        let change = FileChange {
            path: "include/lamp.h".into(),
            base: line,
            head: line,
        };
        let report = run_with(verifies_forms(), &base, &head, Some(vec![change]), None);
        assert_eq!(
            selected(&report),
            [
                ("tests/lamp.cpp", "Lamp.HasLevel"),
                ("tests/test_lamp.py", "test_lamp")
            ]
        );
        assert!(report
            .related_implementations
            .iter()
            .all(|related| related.path == "src/lamp.c"));
        assert_eq!(
            status(&report, "include/lamp.h"),
            FileAnalysisStatus::Analyzed
        );
        assert!(report.selection_complete, "{:?}", report.findings);
    }

    #[trace("FR-099-AC-18")]
    #[test]
    fn a_header_that_becomes_cpp_is_reported_in_both_languages_and_not_related_to_itself() {
        let path = "include/lamp.h";
        let report = run(
            &[(
                path,
                "// implements: FR-001-AC-1\nstruct Lamp {\n  int level;\n};\n",
            )],
            &[(
                path,
                "// implements: FR-001-AC-1\nclass Lamp {\n public:\n  int level;\n};\n",
            )],
        );
        let languages: Vec<_> = report
            .changed_files
            .iter()
            .map(|file| (file.side, file.language.as_deref(), file.status))
            .collect();
        assert_eq!(
            languages,
            [
                (RevisionSide::Base, Some("c"), FileAnalysisStatus::Analyzed),
                (
                    RevisionSide::Head,
                    Some("cpp"),
                    FileAnalysisStatus::Analyzed
                ),
            ]
        );
        assert_eq!(report.findings, []);
        assert_eq!(report.changed_symbols.len(), 2);
        assert_eq!(report.related_implementations, []);
    }

    #[trace("FR-099-AC-18")]
    #[test]
    fn disabled_code_gives_no_test_and_no_tag_finding() {
        let source = format!("{GTEST}#if 0\n// trace: FR-009-AC-1\nTEST(Cart, Old) {{}}\n#endif\n// trace: FR-001-AC-1\nTEST(Cart, Now) {{}}\n");
        let report = run(&[], &[("tests/cart.cpp", &source)]);
        assert_eq!(report.findings, []);
        assert_eq!(selected(&report), [("tests/cart.cpp", "Cart.Now")]);
    }

    /// A change of the given line on both sides of one file.
    fn both_lines(path: &str, line: usize) -> Option<Vec<FileChange>> {
        let lines = Some(LineRange {
            start: line,
            end: line,
        });
        Some(vec![FileChange {
            path: path.into(),
            base: lines,
            head: lines,
        }])
    }

    #[trace("FR-099-AC-2", "FR-099-AC-25")]
    #[test]
    fn a_line_of_a_namespace_outside_its_members_is_unmapped() {
        let source = |value: &str| {
            format!("namespace pitch {{\nconstexpr double kMax = {value};\nint load() {{ return 1; }}\n}}\n")
        };
        let (before, after) = (source("8.0"), source("9.0"));
        let path = "src/a.cpp";
        let change = |line| {
            run_with(
                verifies_forms(),
                &[(path, &before)],
                &[(path, &after)],
                both_lines(path, line),
                None,
            )
        };
        assert_eq!(change(2).unmapped_changes.len(), 2);
        assert!(!change(2).selection_complete);
        let member = change(3);
        assert_eq!(member.unmapped_changes, []);
        assert_eq!(unlinked(&member), ["pitch.load"]);
    }

    #[trace("FR-099-AC-25")]
    #[test]
    fn a_changed_fixture_selects_its_tests_and_those_of_derived_fixtures() {
        let base = format!("{GTEST}class CartTest : public ::testing::Test {{\n public:\n  int count = 1;\n}};\nTEST_F(CartTest, Adds) {{}}\nTEST(Other, Runs) {{}}\n");
        let derived = format!("{GTEST}#include \"cart.h\"\nclass BigCartTest : public CartTest {{}};\nTEST_F(BigCartTest, Drops) {{}}\n");
        let head = [
            ("tests/cart.cpp", base.as_str()),
            ("tests/derived.cpp", derived.as_str()),
        ];
        let changes = head_lines("tests/cart.cpp", 4, 4);
        let report = run_with(verifies_forms(), &[], &head, changes, None);
        assert_eq!(
            selected(&report),
            [
                ("tests/cart.cpp", "CartTest.Adds"),
                ("tests/derived.cpp", "BigCartTest.Drops")
            ]
        );
        assert_eq!(shared(&report), ["CartTest"]);
        assert!(!report.selection_complete);
    }

    #[trace("FR-099-AC-17")]
    #[test]
    fn a_deletion_that_makes_the_head_unread_gives_a_status_on_each_side() {
        use FileAnalysisStatus::{Analyzed, PartlyAnalyzed};
        let base = format!("{GTEST}// trace: FR-001-AC-1\nTEST(Cart, IsEmpty) {{}}\n");
        let head = base.replacen(GTEST, "", 1);
        let path = "tests/cart.cpp";
        let report = run_with(
            verifies_forms(),
            &[(path, &base)],
            &[(path, &head)],
            deleted_lines(path, 1, 1),
            None,
        );
        assert_eq!(
            statuses(&report),
            [
                (path, RevisionSide::Base, Analyzed),
                (path, RevisionSide::Head, PartlyAnalyzed)
            ]
        );
        assert!(!report.selection_complete);
    }

    const FIXTURE: &str = "#include \"unity_fixture.h\"\n\nTEST_GROUP(Cart);\n\nTEST_SETUP(Cart)\n{\n  reset();\n}\n\nTEST_TEAR_DOWN(Cart)\n{\n}\n\n// trace: FR-001-AC-1\nTEST(Cart, Works)\n{\n  TEST_ASSERT_TRUE(1);\n}\n\n// trace: FR-009-AC-1\nTEST(Cart, Other) { TEST_ASSERT(1); }\n\n// trace: FR-001-AC-1\nIGNORE_TEST(Cart, Later)\n{\n}\n";
    const FIXTURE_RUNNER: &str = "#include \"unity_fixture.h\"\n\nTEST_GROUP_RUNNER(Cart)\n{\n  RUN_TEST_CASE(Cart, Works);\n  RUN_TEST_CASE(Cart, Other);\n}\n";

    #[trace("FR-099-AC-28")]
    #[test]
    fn a_unity_fixture_test_is_selected_by_its_id() {
        let source = "#include \"unity_fixture.h\"\n// trace: FR-001-AC-1\nTEST(Cart, Works) {\n  TEST_ASSERT(1);\n}\n";
        let report = run_beside(verifies_forms(), "t/a.c", source);
        assert_eq!(selected(&report), [("t/a.c", "Cart.Works")]);
        assert_eq!(report.selected_tests[0].filter, TestFilter::Inexpressible);
        assert!(report.selection_complete, "{:?}", report.findings);
    }

    #[trace("FR-099-AC-28", "FR-051-AC-68")]
    #[test]
    fn a_unity_fixture_test_inside_a_linkage_guard_is_selected() {
        let source = "#include \"unity_fixture.h\"\n#ifdef __cplusplus\nextern \"C\" {\n#endif\n// trace: FR-001-AC-1\nTEST(Cart, Works) {\n  TEST_ASSERT(1);\n}\n#ifdef __cplusplus\n}\n#endif\n";
        let report = run_beside(verifies_forms(), "t/a.c", source);
        assert_eq!(selected(&report), [("t/a.c", "Cart.Works")]);
        assert!(report.selection_complete, "{:?}", report.findings);
    }

    #[trace("FR-099-AC-23")]
    #[test]
    fn an_unchanged_fixture_file_without_the_include_is_unavailable() {
        let runner = FIXTURE_RUNNER.replace("#include \"unity_fixture.h\"", "#include \"all.h\"");
        let setup =
            "#include \"all.h\"\n\nTEST_GROUP(Cart);\n\nTEST_SETUP(Cart)\n{\n  reset();\n}\n";
        let tear_down = "#include \"all.h\"\n\nTEST_TEAR_DOWN(Cart)\n{\n}\n";
        for source in [runner.as_str(), setup, tear_down] {
            let report = run_beside(verifies_forms(), "t/a.c", source);
            assert!(
                report.findings.iter().any(|finding| matches!(
                    finding,
                    ImpactFinding::ExtractionUnavailable { path, side: RevisionSide::Head, .. }
                        if path == "t/a.c"
                )),
                "{source}: {:?}",
                report.findings
            );
            assert!(!report.selection_complete);
        }
    }

    #[trace("FR-099-AC-28", "FR-099-AC-19")]
    #[test]
    fn a_unity_fixture_file_is_read_in_full() {
        let files = [("t/cart.c", FIXTURE), ("t/cart_runner.c", FIXTURE_RUNNER)];
        let report = run_beside(verifies_forms(), "t/cart.c", FIXTURE);
        assert_eq!(
            selected(&report),
            [("t/cart.c", "Cart.Later"), ("t/cart.c", "Cart.Works")]
        );
        assert!(report.selection_complete, "{:?}", report.findings);

        let report = run(&[], &files);
        assert_eq!(
            unresolved(&report),
            [("Cart.Other", "FR-009-AC-1", RevisionSide::Head)]
        );
        for path in ["t/cart.c", "t/cart_runner.c"] {
            assert_eq!(status(&report, path), FileAnalysisStatus::Analyzed);
        }
        assert_eq!(unlinked(&report), Vec::<&str>::new());
    }

    #[trace("FR-099-AC-28")]
    #[test]
    fn a_change_of_a_fixture_hook_selects_the_tests_of_its_group() {
        let head = [("t/cart.c", FIXTURE), ("t/cart_runner.c", FIXTURE_RUNNER)];
        for (path, line, hook) in [
            ("t/cart.c", 7, "Cart.TEST_SETUP"),
            ("t/cart_runner.c", 5, "Cart.TEST_GROUP_RUNNER"),
        ] {
            let changes = head_lines(path, line, line);
            let report = run_with(verifies_forms(), &[], &head, changes, None);
            assert_eq!(
                selected(&report),
                [
                    ("t/cart.c", "Cart.Later"),
                    ("t/cart.c", "Cart.Other"),
                    ("t/cart.c", "Cart.Works")
                ],
                "{path}"
            );
            assert_eq!(shared(&report), [hook]);
            assert_eq!(unlinked(&report), Vec::<&str>::new());
            assert!(!report.selection_complete);
        }
        assert_eq!(
            open_after("t/cart.c", 3, FIXTURE),
            [LineRange { start: 3, end: 3 }]
        );
    }

    #[trace("FR-099-AC-28", "FR-099-AC-23")]
    #[test]
    fn a_fixture_test_that_is_not_counted_leaves_the_selection_incomplete() {
        let conditional =
            "#include \"unity_fixture.h\"\n#ifdef SLOW\nTEST(Cart, Slow) {}\n#endif\n";
        let redefined = "#include \"unity_fixture.h\"\n#define TEST(g, n) void g##n(void)\nTEST(Cart, Own) {}\n";
        for source in [conditional, redefined] {
            let report = run(&[], &[("t/a.c", source)]);
            assert_eq!(selected(&report), []);
            assert_eq!(
                status(&report, "t/a.c"),
                FileAnalysisStatus::PartlyAnalyzed,
                "{source}"
            );
        }
        let broken = "#include \"unity_fixture.h\"\n// trace: FR-001-AC-1\nTEST(Cart, Broken) {\n  int x = ;\n}\n";
        let report = run_beside(verifies_forms(), "t/a.c", broken);
        assert_eq!(unread_test_tags(&report), [("Cart.Broken", 2)]);
        assert!(!report.selection_complete);
    }

    #[trace("FR-099-AC-25", "FR-099-AC-23")]
    #[test]
    fn a_test_that_was_not_read_in_an_unchanged_file_makes_the_selection_incomplete() {
        let broken =
            format!("{GTEST}// trace: FR-001-AC-1\nTEST(Cart, Broken) {{\n  int x = ;\n}}\n");
        let good = format!("{GTEST}// trace: FR-001-AC-1\nTEST(Cart, Works) {{}}\n");
        let fixture = "// trace: FR-001-AC-1\nTEST(Cart, Works) {\n  TEST_ASSERT(1);\n}\n";
        let report = run_beside(verifies_forms(), "t/a.cpp", &broken);
        assert_eq!(unread_test_tags(&report), [("Cart.Broken", 2)]);
        let report = run_beside(verifies_forms(), "t/a.c", fixture);
        assert_eq!(selected(&report), []);
        // Without the include the macro is not read, and neither is the file.
        assert!(
            report.findings.iter().any(|finding| matches!(
                finding,
                ImpactFinding::ExtractionUnavailable { path, side: RevisionSide::Head, .. }
                    if path == "t/a.c"
            )),
            "{:?}",
            report.findings
        );
        assert!(!report.selection_complete);

        let mut forms = verifies_forms();
        forms.retain(|form| form["language"] != "cpp");
        let report = run_beside(forms, "t/a.cpp", &good);
        assert_eq!(selected(&report), []);
        assert!(report
            .findings
            .contains(&ImpactFinding::UnreadLanguageTags {
                language: "cpp".into(),
                relation: TagRelation::Verifies,
            }));

        let report = run_beside(verifies_forms(), "t/a.cpp", &good);
        assert_eq!(selected(&report), [("t/a.cpp", "Cart.Works")]);
        assert!(report.selection_complete, "{:?}", report.findings);
    }

    const RUNNER: &str = "#include \"unity.h\"\nvoid test_empty(void);\nint main(void) {\n  UNITY_BEGIN();\n  RUN_TEST(test_empty);\n  return UNITY_END();\n}\n";

    #[trace("FR-099-AC-17", "FR-099-AC-19", "FR-099-AC-24")]
    #[test]
    fn a_unity_test_that_another_file_registers_is_a_test() {
        let run_with_id = |id: &str| {
            let source =
                format!("#include \"unity.h\"\n// trace: {id}\nvoid test_empty(void) {{}}\n");
            run(
                &[],
                &[("tests/cart.c", &source), ("tests/runner.c", RUNNER)],
            )
        };
        let wrong = run_with_id("FR-009-AC-1");
        assert_eq!(
            unresolved(&wrong),
            [("test_empty", "FR-009-AC-1", RevisionSide::Head)]
        );
        let valid = run_with_id("FR-001-AC-1");
        assert!(tag_findings(&valid).is_empty(), "{valid:?}");
        for report in [wrong, valid] {
            assert_eq!(selected(&report), [("tests/cart.c", "test_empty")]);
            assert_eq!(
                status(&report, "tests/runner.c"),
                FileAnalysisStatus::Analyzed
            );
        }
    }

    #[trace("FR-099-AC-4", "FR-099-AC-24")]
    #[test]
    fn every_way_to_register_a_unity_test_selects_it() {
        let test = "#include \"unity.h\"\n// trace: FR-001-AC-1\nvoid test_load(void) {}\n";
        let helper = "#include \"unity.h\"\nvoid test_load(void);\nstatic void run_all(void) {\n  RUN_TEST(test_load);\n}\nint main(void) {\n  UNITY_BEGIN();\n  run_all();\n  return UNITY_END();\n}\n";
        let generated = "#include \"unity.h\"\nextern void test_load(void);\nint main(void) {\n  UnityBegin(\"test_load.c\");\n  run_test(test_load, \"test_load\", 3);\n  return UnityEnd();\n}\n";
        let code = |value: u8| {
            format!("// implements: FR-001-AC-1\nint load(void) {{ return {value}; }}\n")
        };
        let (before, after) = (code(1), code(2));
        let with_runner = |runner: &str| {
            let others = [("tests/runner.c", runner), ("tests/test_load.c", test)];
            let base = [&others[..], &[("src/load.c", before.as_str())]].concat();
            let head = [&others[..], &[("src/load.c", after.as_str())]].concat();
            run(&base, &head)
        };
        for runner in [helper, generated] {
            let report = with_runner(runner);
            assert_eq!(selected(&report), [("tests/test_load.c", "test_load")]);
            assert!(report.selection_complete, "{:?}", report.findings);
        }

        // Without a registration in the tree the tag is named, not the test.
        let disabled = helper.replace(
            "  RUN_TEST(test_load);",
            "#if 0\n  RUN_TEST(test_load);\n#endif",
        );
        for runner in ["int main(void) { return 0; }\n", &disabled] {
            let report = with_runner(runner);
            assert_eq!(selected(&report), []);
            assert_eq!(unread_test_tags(&report), [("test_load", 2)]);
            assert!(!report.selection_complete);
        }
    }

    #[trace("FR-099-AC-24")]
    #[test]
    fn a_registration_does_not_reach_a_static_function_of_another_file() {
        let head = [
            (
                "tests/other.c",
                "// implements: FR-001-AC-1\nstatic void test_empty(void) {}\n",
            ),
            ("tests/runner.c", RUNNER),
        ];
        let changes = head_lines("tests/other.c", 2, 2);
        let report = run_with(verifies_forms(), &[], &head, changes, None);
        assert_eq!(selected(&report), []);
        assert_eq!(report.changed_symbols[0].kind, "function");
    }

    #[trace("FR-099-AC-18", "FR-099-AC-25", "FR-099-AC-24")]
    #[test]
    fn a_change_of_a_unity_hook_selects_the_tests_of_its_program() {
        let tests = "#include \"unity.h\"\nvoid setUp(void) { reset(); }\nvoid tearDown(void) {}\nvoid test_empty(void) {}\n";
        let head = [("tests/cart.c", tests), ("tests/runner.c", RUNNER)];
        for (path, line) in [("tests/cart.c", 2), ("tests/runner.c", 4)] {
            let changes = head_lines(path, line, line);
            let report = run_with(verifies_forms(), &[], &head, changes, None);
            assert_eq!(selected(&report), [("tests/cart.c", "test_empty")]);
            assert_eq!(shared(&report).len(), 1);
            assert!(!report.selection_complete);
        }
    }

    #[trace("FR-099-AC-2")]
    #[test]
    fn a_blank_line_that_parts_a_tag_or_ends_a_macro_is_a_change() {
        let line_2 = [LineRange { start: 2, end: 2 }];
        let tag = "// implements: FR-001-AC-1\n\nint a(void) { return 1; }\n";
        let continued = "#define LIMIT \\\n\nint a(void) { return 1; }\n";
        let raw = "const char* t = R\"(a\n\nb)\";\n";
        for (path, source) in [("src/a.c", tag), ("src/b.c", continued), ("src/a.cpp", raw)] {
            assert_eq!(open_after(path, 2, source), line_2, "{path}");
        }
        let plain = "// implements: FR-001-AC-1\nint a(void) { return 1; }\n\n// implements: FR-001-AC-1\nint b(void) { return 1; }\n";
        assert_eq!(open_after("src/a.c", 3, plain), []);
    }

    #[trace("FR-099-AC-25")]
    #[test]
    fn an_edit_in_the_body_of_a_test_gives_a_complete_selection() {
        let google = format!("{GTEST}class CartTest : public ::testing::Test {{}};\nTEST_F(CartTest, Adds) {{\n  EXPECT_EQ(1, 1);\n}}\n");
        for (path, line, source, test) in [
            ("t/cart.cpp", 4, google.as_str(), "CartTest.Adds"),
            ("t/cart.c", 6, UNITY, "test_empty"),
        ] {
            let source = source.replace("// trace: ID", "// A comment.");
            let changes = head_lines(path, line, line);
            let report = run_with(verifies_forms(), &[], &[(path, &source)], changes, None);
            assert_eq!(selected(&report), [(path, test)]);
            assert!(report.selection_complete, "{path}: {report:?}");
        }
    }

    #[trace("FR-099-AC-25")]
    #[test]
    fn a_line_that_a_test_shares_with_other_code_is_open() {
        let mixed = format!("{GTEST}TEST(Cart, Adds) {{}} int limit = 1;\n");
        let tests = format!("{GTEST}TEST(Cart, Adds) {{}} TEST(Cart, Drops) {{}}\n");
        assert_eq!(
            open_after("t/a.cpp", 2, &mixed),
            [LineRange { start: 2, end: 2 }]
        );
        assert_eq!(open_after("t/a.cpp", 2, &tests), []);
        // The node of an include ends on the line of the test.
        let single = format!("{GTEST}TEST(Cart, Adds) {{}}\n");
        assert_eq!(open_after("t/a.cpp", 2, &single), []);
    }

    #[trace("FR-099-AC-25")]
    #[test]
    fn a_fixture_under_an_alias_leaves_the_selection_open() {
        let source = format!("{GTEST}class CartTest : public ::testing::Test {{\n public:\n  int n = 1;\n}};\nusing CartDeathTest = CartTest;\nTEST_F(CartTest, Adds) {{}}\nTEST_F(CartDeathTest, Dies) {{}}\n");
        let path = "t/a.cpp";
        let changes = head_lines(path, 4, 4);
        let report = run_with(verifies_forms(), &[], &[(path, &source)], changes, None);
        assert_eq!(selected(&report), [(path, "CartTest.Adds")]);
        assert_eq!(shared(&report), ["CartTest"]);
        assert!(!report.selection_complete);
    }

    #[trace("FR-099-AC-25", "FR-099-AC-24")]
    #[test]
    fn a_test_that_loses_its_registration_leaves_the_selection_open() {
        let tests = "#include \"unity.h\"\nvoid test_a(void) {}\n// trace: FR-001-AC-1\nvoid test_b(void) {}\n";
        let base = "#include \"unity.h\"\nint main(void) {\n  UNITY_BEGIN();\n  RUN_TEST(test_a);\n  RUN_TEST(test_b);\n  return UNITY_END();\n}\n";
        let head = base.replace("  RUN_TEST(test_b);\n", "");
        let (cart, runner) = (("t/cart.c", tests), "t/runner.c");
        let without_line = run_with(
            verifies_forms(),
            &[cart, (runner, base)],
            &[cart, (runner, &head)],
            deleted_lines(runner, 5, 5),
            None,
        );
        assert_eq!(selected(&without_line), [("t/cart.c", "test_a")]);
        let without_file = run(&[cart, (runner, base)], &[cart]);
        assert_eq!(selected(&without_file), []);
        for report in [without_line, without_file] {
            assert_eq!(shared(&report), ["main"]);
            assert!(!report.selection_complete);
        }
    }

    #[trace("FR-099-AC-24")]
    #[test]
    fn a_redefined_registration_registers_nothing() {
        let define = "#undef RUN_TEST\n#define RUN_TEST(f) ((void)0)\n";
        let in_condition = format!("#ifdef QUICK\n{define}#endif\n");
        for lines in [define, "#undef RUN_TEST\n", &in_condition] {
            let runner = RUNNER.replacen('\n', &format!("\n{lines}"), 1);
            let test = "#include \"unity.h\"\nvoid test_empty(void) {}\n";
            let head = [("t/cart.c", test), ("t/runner.c", runner.as_str())];
            let changes = head_lines("t/cart.c", 2, 2);
            let report = run_with(verifies_forms(), &[], &head, changes, None);
            assert_eq!(selected(&report), []);
            assert!(report.findings.iter().any(|finding| matches!(
                finding,
                ImpactFinding::ExtractionUnavailable { path, reason, .. }
                    if path == "t/runner.c" && reason.contains("RUN_TEST itself")
            )));
        }
    }

    #[trace("FR-099-AC-13", "FR-099-AC-19")]
    #[test]
    fn a_wrong_tag_beside_a_valid_one_is_found() {
        let test = format!("{GTEST}TAGS\nTEST(Cart, IsEmpty) {{}}\n");
        let function = "TAGS\nint load(void) { return 1; }\n";
        for (path, name, source, word) in [
            ("tests/cart.cpp", "Cart.IsEmpty", test.as_str(), "trace"),
            ("src/load.c", "load", function, "implements"),
        ] {
            let run_with_tag = |second: &str| {
                let tags = format!("// {word}: FR-001-AC-1\n// {second}");
                run(&[], &[(path, &source.replace("TAGS", &tags))])
            };
            let wrong = run_with_tag(&format!("{word}: FR-009-AC-1 (partly)"));
            assert_eq!(
                unresolved(&wrong),
                [(name, "FR-009-AC-1", RevisionSide::Head)]
            );
            let known = run_with_tag(&format!("{word}: FR-001-AC-2 (partly)"));
            assert_eq!(non_binding(&known), [(name, "FR-001-AC-2")]);
            assert_eq!(run_with_tag("see FR-001-AC-2").findings, [], "{path}");
        }
    }

    #[trace("FR-099-AC-15", "FR-099-AC-21")]
    #[test]
    fn each_framework_gets_a_filter_of_its_own_program() {
        use TestFilter::{
            CpputestArguments, DisabledGoogleTestName, GoogleTestName, Inexpressible,
        };
        let google = format!("{GTEST}TEST(Cart, IsEmpty) {{}}\nTEST_F(CartTest, IsEmpty) {{}}\nTEST_P(CartRows, Adds) {{}}\nTYPED_TEST(CartTypes, Adds) {{}}\nTYPED_TEST_P(CartAll, Adds) {{}}\nTEST(Cart, DISABLED_Old) {{}}\n");
        let cpputest = "#include \"CppUTest/TestHarness.h\"\nTEST(Group, Runs) {}\nIGNORE_TEST(Group, Skips) {}\n";
        let report = run(
            &[],
            &[
                ("tests/cart.c", UNITY),
                ("tests/google.cpp", &google),
                ("tests/group.cpp", cpputest),
            ],
        );
        let filters: BTreeMap<&str, TestFilter> = report
            .selected_tests
            .iter()
            .map(|test| (test.name.as_str(), test.filter.clone()))
            .collect();
        assert_eq!(
            filters,
            BTreeMap::from([
                (
                    "Cart.DISABLED_Old",
                    DisabledGoogleTestName("Cart.DISABLED_Old".into())
                ),
                ("Cart.IsEmpty", GoogleTestName("Cart.IsEmpty".into())),
                ("CartAll.Adds", GoogleTestName("*CartAll/*.Adds".into())),
                ("CartRows.Adds", GoogleTestName("*CartRows.Adds/*".into())),
                (
                    "CartTest.IsEmpty",
                    GoogleTestName("CartTest.IsEmpty".into())
                ),
                ("CartTypes.Adds", GoogleTestName("CartTypes/*.Adds".into())),
                ("Group.Runs", CpputestArguments("-sg Group -sn Runs".into())),
                (
                    "Group.Skips",
                    CpputestArguments("-ri -sg Group -sn Skips".into())
                ),
                ("test_empty", Inexpressible),
            ])
        );
        let rows = serde_json::to_value(&report).unwrap()["selected_tests"].clone();
        let mut kinds = rows.as_array().unwrap().iter();
        assert!(kinds.any(|row| {
            row["filter_kind"] == "disabled_google_test_name"
                && row["filter"] == "Cart.DISABLED_Old"
        }));
    }

    #[trace("FR-099-AC-8", "FR-099-AC-17")]
    #[test]
    fn a_file_that_was_not_read_in_full_says_so() {
        use FileAnalysisStatus::{PartlyAnalyzed, Unreadable};
        let broken_test =
            format!("{GTEST}// trace: FR-001-AC-1\nTEST(Cart, Broken) {{\n  int x = ;\n}}\n");
        let guarded = format!("{GTEST}#ifdef __cplusplus\nextern \"C\" {{\n#endif\nint a(void);\n#ifdef __cplusplus\n}}\n#endif\n// trace: FR-001-AC-1\nTEST(Cart, Broken) {{\n  int x = ;\n}}\n");
        let cases = [
            ("src/a.c", "int broken( {\n", Unreadable),
            (
                "src/b.c",
                "int b(void) {\n  int x = ;\n  return 1;\n}\n",
                PartlyAnalyzed,
            ),
            // Inside a linkage guard, which extraction reads around.
            ("src/g.c", "#ifdef __cplusplus\nextern \"C\" {\n#endif\nint b(void) {\n  int x = ;\n  return 1;\n}\n#ifdef __cplusplus\n}\n#endif\n", PartlyAnalyzed),
            ("tests/a.cpp", broken_test.as_str(), PartlyAnalyzed),
            ("tests/b.cpp", &guarded, PartlyAnalyzed),
            // The include that makes this a test is missing.
            (
                "tests/c.cpp",
                "// trace: FR-001-AC-1\nTEST(Cart, Uncounted) {}\n",
                PartlyAnalyzed,
            ),
        ];
        for (path, source, expected) in cases {
            let report = run(&[], &[(path, source)]);
            assert_eq!(status(&report, path), expected, "{path}");
            assert!(report.findings.iter().any(|finding| matches!(
                finding,
                ImpactFinding::ExtractionUnavailable { path: found, .. } if found == path
            )));
            assert!(!report.selection_complete);
        }
    }

    #[trace("FR-099-AC-19")]
    #[test]
    fn a_comment_above_a_test_that_does_not_bind_is_checked() {
        let test = |tag: &str, body: &str| {
            let source = format!("{GTEST}{tag}\nTEST(Cart, IsEmpty) {{{body}}}\n");
            run(&[], &[("tests/cart.cpp", &source)])
        };
        let misspelled = test("// traces FR-009-AC-1", "");
        assert_eq!(
            unresolved(&misspelled),
            [("Cart.IsEmpty", "FR-009-AC-1", RevisionSide::Head)]
        );
        let known = test("// traces FR-001-AC-1", "");
        assert_eq!(non_binding(&known), [("Cart.IsEmpty", "FR-001-AC-1")]);
        // An id in the body is data, and one with an unknown prefix is no id.
        let data = test("// see AB-123", " parse(\"FR-009-AC-1\"); ");
        assert_eq!(data.findings, []);
        // The syntax error in the body makes extraction drop the tag.
        let dropped = test("// trace: FR-009-AC-1", " int x = ; ");
        assert_eq!(unresolved(&dropped).len(), 1);
    }

    #[trace("FR-099-AC-16", "FR-099-AC-21")]
    #[test]
    fn callers_are_reported_as_not_searched() {
        for (path, source) in [
            ("src/a.c", "int load(void) { return 1; }\n// implements: FR-001-AC-1\nint use(void) { return load(); }\n"),
            ("src/a.cpp", "int load() { return 1; }\n// implements: FR-001-AC-1\nint use() { return load(); }\n"),
        ] {
            let changes = head_lines(path, 1, 1);
            let report = run_with(verifies_forms(), &[], &[(path, source)], changes, Some(3));
            assert_eq!(report.caller_searches.len(), 1, "{path}");
            assert_eq!(
                report.caller_searches[0].status,
                CallerSearchStatus::LanguageNotSearched
            );
            assert!(!report.selection_complete);
        }
    }
}
