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
                report.findings,
                [ImpactFinding::UnresolvedId {
                    path: path.into(),
                    trace_id: "FR-009-AC-1".into(),
                    symbol: name.into(),
                    side: RevisionSide::Head,
                }],
                "{path}"
            );
            let valid = source.replace("ID", "FR-001-AC-1");
            let report = run(&[], &[(path, &valid)]);
            assert_eq!(report.findings, [], "{path}");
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
        assert_eq!(report.findings, []);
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

    #[trace("FR-099-AC-17", "FR-099-AC-19")]
    #[test]
    fn a_function_that_only_another_file_registers_is_no_test_but_its_wrong_id_is_found() {
        let runner = "#include \"unity.h\"\nvoid test_empty(void);\nint main(void) {\n  UNITY_BEGIN();\n  RUN_TEST(test_empty);\n  return UNITY_END();\n}\n";
        let run_with_id = |id: &str| {
            let source =
                format!("#include \"unity.h\"\n// trace: {id}\nvoid test_empty(void) {{}}\n");
            run(
                &[],
                &[("tests/cart.c", &source), ("tests/runner.c", runner)],
            )
        };
        let report = run_with_id("FR-009-AC-1");
        assert_eq!(
            unresolved(&report),
            [("test_empty", "FR-009-AC-1", RevisionSide::Head)]
        );
        for report in [report, run_with_id("FR-001-AC-1")] {
            assert_eq!(selected(&report), []);
            assert!(unlinked(&report).contains(&"test_empty"));
            assert_eq!(
                status(&report, "tests/runner.c"),
                FileAnalysisStatus::PartlyAnalyzed
            );
            assert!(!report.selection_complete);
        }
        assert_eq!(unresolved(&run_with_id("FR-001-AC-1")), []);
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

    #[trace("FR-099-AC-15", "FR-099-AC-21")]
    #[test]
    fn only_a_plain_google_test_has_a_filter() {
        let google = format!("{GTEST}TEST(Cart, IsEmpty) {{}}\nTEST_F(CartTest, IsEmpty) {{}}\nTEST_P(CartRows, Adds) {{}}\nTYPED_TEST(CartTypes, Adds) {{}}\nTEST(Cart, DISABLED_Old) {{}}\n");
        let cpputest = "#include \"CppUTest/TestHarness.h\"\nTEST(Group, Runs) {}\n";
        let report = run(
            &[],
            &[
                ("tests/cart.c", UNITY),
                ("tests/google.cpp", &google),
                ("tests/group.cpp", cpputest),
            ],
        );
        let filters: BTreeMap<&str, Option<&str>> = report
            .selected_tests
            .iter()
            .map(|test| (test.name.as_str(), test.filter.as_str()))
            .collect();
        assert_eq!(
            filters,
            BTreeMap::from([
                ("Cart.DISABLED_Old", None),
                ("Cart.IsEmpty", Some("Cart.IsEmpty")),
                ("CartRows.Adds", None),
                ("CartTest.IsEmpty", Some("CartTest.IsEmpty")),
                ("CartTypes.Adds", None),
                ("Group.Runs", None),
                ("test_empty", None),
            ])
        );
        assert!(report
            .selected_tests
            .iter()
            .all(|test| !matches!(test.filter, TestFilter::RustTestName(_))));
        let rows = serde_json::to_value(&report).unwrap()["selected_tests"].clone();
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|row| row["filter_kind"] == "google_test_name"
                    && row["filter"] == "Cart.IsEmpty")
        );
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
