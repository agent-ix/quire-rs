//! FR-099 for C#. Its extractor is opt-in.

use super::*;

const PUMP: &str = "namespace Plant;\nclass Pump {\n  [Implements(\"FR-001-AC-1\")] public void Start() {\n    On();\n  }\n}\n";

#[cfg(not(feature = "csharp-symbols"))]
#[trace("FR-099-AC-27")]
#[test]
fn a_csharp_file_without_its_extractor_is_not_analyzed() {
    let report = run(&[], &[("src/Pump.cs", PUMP)]);
    let file = &report.changed_files[0];
    assert_eq!(file.status, FileAnalysisStatus::LanguageNotInBuild);
    assert_eq!(file.language.as_deref(), Some("csharp"));
    assert!(!report.selection_complete);
}

#[cfg(feature = "csharp-symbols")]
mod with_extractor {
    use super::*;
    use quire_rs::impact::TestFilter;

    fn tests(id: &str) -> String {
        format!("namespace Plant.Tests;\npublic class PumpTests {{\n  [Fact, Trace(\"{id}\")]\n  public void Starts() {{ }}\n  void Help() {{ }}\n}}\n")
    }

    #[trace("FR-099-AC-27")]
    #[test]
    fn a_changed_method_selects_the_tests_of_its_id() {
        let tests = tests("FR-001-AC-1");
        let base = PUMP.replace("On();", "Off();");
        let report = run(
            &[("src/Pump.cs", &base), ("tests/PumpTests.cs", &tests)],
            &[("src/Pump.cs", PUMP), ("tests/PumpTests.cs", &tests)],
        );
        assert_eq!(report.changed_files[0].status, FileAnalysisStatus::Analyzed);
        assert_eq!(
            selected(&report),
            [("tests/PumpTests.cs", "Plant.Tests.PumpTests.Starts")]
        );
        assert_eq!(
            report.selected_tests[0].filter,
            TestFilter::DotnetTestFilter("FullyQualifiedName~PumpTests.Starts".into())
        );
        // The class has no mark of its own; the namespace needs none.
        assert_eq!(unlinked(&report), ["Plant.Pump"]);
    }

    #[trace("FR-099-AC-27")]
    #[test]
    fn an_edited_test_is_selected_and_its_wrong_id_is_a_finding() {
        for (id, is_wrong) in [("FR-001-AC-1", false), ("FR-009-AC-1", true)] {
            let source = tests(id);
            let report = run(&[], &[("tests/PumpTests.cs", &source)]);
            assert_eq!(
                selected(&report),
                [("tests/PumpTests.cs", "Plant.Tests.PumpTests.Starts")]
            );
            assert_eq!(!unresolved(&report).is_empty(), is_wrong, "{id}");
            // The class, its helper and the namespace are no production code.
            assert_eq!(unlinked(&report), [""; 0]);
        }
        let generic = tests("FR-001-AC-1").replace("class PumpTests", "class PumpTests<T>");
        let report = run(&[], &[("tests/PumpTests.cs", &generic)]);
        assert_eq!(report.selected_tests[0].filter, TestFilter::Inexpressible);
    }

    #[trace("FR-099-AC-27")]
    #[test]
    fn a_method_without_a_mark_is_unlinked_and_a_left_out_branch_is_partly_analyzed() {
        let bare = PUMP.replace("[Implements(\"FR-001-AC-1\")] ", "");
        let report = run(&[], &[("src/Pump.cs", &bare)]);
        assert!(unlinked(&report).contains(&"Plant.Pump.Start"));
        assert!(!unlinked(&report).contains(&"Plant"));
        let parted = "class Pump {\n[Implements(\"FR-001-AC-1\")]\n#if X\nvoid M(int a)\n#else\nvoid M(byte a)\n#endif\n{ }\n}\n";
        let report = run(&[], &[("src/Pump.cs", parted)]);
        assert_eq!(
            report.changed_files[0].status,
            FileAnalysisStatus::PartlyAnalyzed
        );
        assert!(!report.selection_complete);
        let whole = parted.replace("#if X\n", "#if true\n");
        let report = run(&[], &[("src/Pump.cs", &whole)]);
        assert_eq!(report.changed_files[0].status, FileAnalysisStatus::Analyzed);
    }

    const CONTRACT: &str = "namespace Plant;\npublic abstract class PumpContract {\n  [Fact, Trace(\"FR-001-AC-1\")]\n  public void Starts() {\n    On();\n  }\n}\n";
    const DERIVED: &str = "namespace Plant;\npublic class FastPumpTests : PumpContract { }\n";

    fn shared(report: &ImpactReport) -> bool {
        report
            .findings
            .iter()
            .any(|finding| matches!(finding, ImpactFinding::SharedTestCodeChanged { .. }))
    }

    fn filter(report: &ImpactReport) -> &TestFilter {
        &report.selected_tests[0].filter
    }

    #[trace("FR-099-AC-27", "FR-099-AC-25")]
    #[test]
    fn a_changed_test_that_another_class_can_run_is_not_a_complete_selection() {
        let concrete = CONTRACT.replace("abstract ", "");
        let alias = "using Contract = Plant.PumpContract;\n";
        for (class, other, is_shared) in [
            (CONTRACT, DERIVED, true),
            (CONTRACT, "", true),
            (&concrete, DERIVED, true),
            (&concrete, alias, true),
            (&concrete, "", false),
        ] {
            // Only the line in the body of the test changed.
            let report = run_with(
                verifies_forms(),
                &[],
                &[("tests/B.cs", class), ("tests/D.cs", other)],
                head_lines("tests/B.cs", 5, 5),
                None,
            );
            assert_eq!(selected(&report).len(), 1, "{report:?}");
            assert_eq!(shared(&report), is_shared, "{class}{other}");
            assert_eq!(report.selection_complete, !is_shared, "{report:?}");
        }
    }

    #[trace("FR-099-AC-27")]
    #[test]
    fn a_test_that_runs_under_another_class_name_is_filtered_by_its_method() {
        let by_method = TestFilter::DotnetTestFilter("FullyQualifiedName~.Starts".into());
        let by_class =
            TestFilter::DotnetTestFilter("FullyQualifiedName~PumpContract.Starts".into());
        let concrete = CONTRACT.replace("abstract ", "");
        let fixture = concrete.replace("public class", "[TestFixture(5)]\npublic class");
        let plain = concrete.replace("public class", "[TestFixture()]\npublic class");
        let generic = CONTRACT.replace("PumpContract", "PumpContract<T>");
        for (class, other, expected) in [
            (CONTRACT, "", &by_method),
            (&concrete, DERIVED, &by_method),
            (&fixture, "", &by_method),
            (&generic, "", &by_method),
            (&plain, "", &by_class),
        ] {
            let report = run(&[], &[("tests/B.cs", class), ("tests/D.cs", other)]);
            assert_eq!(filter(&report), expected, "{class}{other}");
        }
    }

    #[trace("FR-099-AC-27")]
    #[test]
    fn production_code_beside_a_test_in_a_namespace_is_unlinked() {
        let source = "class Pump {\n  void Start() {\n    On();\n  }\n}\nclass PumpTests {\n  [Fact, Trace(\"FR-001-AC-1\")]\n  void Starts() { }\n}\n";
        for head in [
            source.to_owned(),
            format!("namespace Plant;\n{source}"),
            format!("namespace Plant {{\n{source}}}\n"),
        ] {
            let line = head.lines().position(|line| line.contains("On()")).unwrap() + 1;
            let report = run_with(
                verifies_forms(),
                &[],
                &[("src/Pump.cs", &head)],
                head_lines("src/Pump.cs", line, line),
                None,
            );
            let found = unlinked(&report);
            assert_eq!(found.len(), 2, "{head}{report:?}");
            assert!(found[1].ends_with("Pump.Start"), "{found:?}");
            assert_eq!(selected(&report), []);
            assert!(!shared(&report), "{report:?}");
        }
    }
}
