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
}
