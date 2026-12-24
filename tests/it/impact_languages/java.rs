//! FR-099 for Java. Its extractor is opt-in.

use super::*;

const PUMP: &str = "package plant;\nclass Pump {\n  @Implements(\"FR-001-AC-1\") public void start() {\n    on();\n  }\n}\n";

#[cfg(not(feature = "java-symbols"))]
#[trace("FR-099-AC-28")]
#[test]
fn a_java_file_without_its_extractor_is_not_analyzed() {
    let report = run(&[], &[("src/Pump.java", PUMP)]);
    let file = &report.changed_files[0];
    assert_eq!(file.status, FileAnalysisStatus::LanguageNotInBuild);
    assert_eq!(file.language.as_deref(), Some("java"));
    assert!(!report.selection_complete);
}

#[cfg(feature = "java-symbols")]
mod with_extractor {
    use super::*;
    use quire_rs::impact::TestFilter;

    fn tests(id: &str) -> String {
        format!("package plant;\nimport module java.base;\npublic class PumpTest {{\n  @Test\n  @Trace(\"{id}\")\n  void starts() {{ }}\n  void help() {{ }}\n}}\n")
    }

    /// The filter of the one test in a new file.
    fn filter(source: &str) -> TestFilter {
        let report = run(&[], &[("test/PumpTest.java", source)]);
        assert_eq!(report.selected_tests.len(), 1, "{source}");
        report.selected_tests[0].filter.clone()
    }

    #[trace("FR-099-AC-28")]
    #[test]
    fn a_changed_method_selects_the_tests_of_its_id() {
        let tests = tests("FR-001-AC-1");
        let base = PUMP.replace("on();", "off();");
        let report = run(
            &[("src/Pump.java", &base), ("test/PumpTest.java", &tests)],
            &[("src/Pump.java", PUMP), ("test/PumpTest.java", &tests)],
        );
        assert_eq!(report.changed_files[0].status, FileAnalysisStatus::Analyzed);
        assert_eq!(
            selected(&report),
            [("test/PumpTest.java", "plant.PumpTest.starts")]
        );
        assert_eq!(
            report.selected_tests[0].filter,
            TestFilter::JavaMethod("plant.PumpTest#starts".into())
        );
        assert_eq!(unlinked(&report), ["plant.Pump"]);
    }

    #[trace("FR-099-AC-28")]
    #[test]
    fn an_edited_test_is_selected_and_its_wrong_id_is_a_finding() {
        for (id, is_wrong) in [("FR-001-AC-1", false), ("FR-009-AC-1", true)] {
            let source = tests(id);
            let report = run(&[], &[("test/PumpTest.java", &source)]);
            assert_eq!(
                selected(&report),
                [("test/PumpTest.java", "plant.PumpTest.starts")]
            );
            assert_eq!(!unresolved(&report).is_empty(), is_wrong, "{id}");
            // The class and its helper are no production code.
            assert_eq!(unlinked(&report), [""; 0]);
        }
    }

    #[trace("FR-099-AC-28")]
    #[test]
    fn a_filter_names_the_binary_class_and_an_inherited_test_has_none() {
        let nested = "package a.b;\nclass T {\n  @Nested class In {\n    @Nested class Deep { @Test void t() { } }\n  }\n}\n";
        assert_eq!(
            filter(nested),
            TestFilter::JavaMethod("a.b.T$In$Deep#t".into())
        );
        assert_eq!(
            filter("class T { @Test void t() { } }\n"),
            TestFilter::JavaMethod("T#t".into())
        );
        for inherited in [
            "public abstract class T { @Test void t() { } }\n",
            "interface T { @Test default void t() { } }\n",
            "abstract class T { @Nested class In { @Test void t() { } } }\n",
            "interface T { @Nested class In { @Test void t() { } } }\n",
        ] {
            assert_eq!(filter(inherited), TestFilter::Inexpressible, "{inherited}");
        }
    }

    #[trace("FR-099-AC-28", "FR-099-AC-25")]
    #[test]
    fn a_changed_test_that_another_class_can_run_is_not_a_complete_selection() {
        let open = "package plant;\npublic class Rig {\n  @Test\n  @Trace(\"FR-001-AC-1\")\n  void starts() {\n    on();\n  }\n}\n";
        let base = open.replace("class", "abstract class");
        let contract = open
            .replace("class", "interface")
            .replace("void", "default void");
        let derived = "package plant;\nclass FastRig extends Rig { }\n";
        let bound = "package plant;\nclass FastRig implements Rig { }\n";
        for (class, other, is_shared) in [
            (open, derived, true),
            (&base, "", true),
            (&contract, bound, true),
            (open, "", false),
        ] {
            // Only the line in the body of the test changed.
            let report = run_with(
                verifies_forms(),
                &[],
                &[("test/Rig.java", class), ("test/FastRig.java", other)],
                head_lines("test/Rig.java", 6, 6),
                None,
            );
            assert_eq!(selected(&report).len(), 1, "{report:?}");
            let mut findings = report.findings.iter();
            let shared = findings.any(|f| matches!(f, ImpactFinding::SharedTestCodeChanged { .. }));
            assert_eq!(shared, is_shared, "{class}{other}");
            assert_eq!(report.selection_complete, !is_shared, "{report:?}");
        }
    }

    #[trace("FR-099-AC-28", "FR-099-AC-25")]
    #[test]
    fn a_nested_test_under_a_base_type_is_not_a_complete_selection() {
        let open = "package plant;\npublic class Rig {\n  @Nested class In {\n    @Test\n    void starts() {\n      on();\n    }\n  }\n}\n";
        let base = open.replace("public class", "abstract class");
        let contract = open.replace("public class", "interface");
        let derived = "package plant;\nclass FastRig extends Rig { }\n";
        let bound = "package plant;\nclass FastRig implements Rig { }\n";
        for (class, other, is_shared) in [
            (open, derived, true),
            (&base, derived, true),
            (&contract, bound, true),
            (open, "", false),
        ] {
            // Only the line in the body of the test changed.
            let report = run_with(
                verifies_forms(),
                &[],
                &[("test/Rig.java", class), ("test/FastRig.java", other)],
                head_lines("test/Rig.java", 6, 6),
                None,
            );
            assert_eq!(selected(&report).len(), 1, "{report:?}");
            let mut findings = report.findings.iter();
            let shared = findings.any(|f| matches!(f, ImpactFinding::SharedTestCodeChanged { .. }));
            assert_eq!(shared, is_shared, "{class}{other}");
            assert_eq!(report.selection_complete, !is_shared, "{report:?}");
        }
    }

    #[trace("FR-099-AC-28")]
    #[test]
    fn a_changed_helper_selects_the_tests_of_the_classes_that_extend_its_class() {
        let base = "package plant;\nabstract class Rig {\n  void prime() { a(); }\n  @Test void primes() { }\n}\n";
        let head = base.replace("a();", "b();");
        let tests = "package plant;\nclass PumpTest extends Rig {\n  @Test void starts() { prime(); }\n}\nclass Other { @Test void idles() { } }\n";
        let report = run(
            &[("test/Rig.java", base), ("test/PumpTest.java", tests)],
            &[("test/Rig.java", &head), ("test/PumpTest.java", tests)],
        );
        let mut names: Vec<_> = selected(&report)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["plant.PumpTest.starts", "plant.Rig.primes"]);
    }

    #[trace("FR-099-AC-28")]
    #[test]
    fn a_method_without_a_mark_is_unlinked_and_a_broken_file_is_not_analyzed() {
        let bare = PUMP.replace("@Implements(\"FR-001-AC-1\") ", "");
        let report = run(&[], &[("src/Pump.java", &bare)]);
        assert!(unlinked(&report).contains(&"plant.Pump.start"));
        let broken = PUMP.replace("on();", "if (x) {");
        let report = run(&[], &[("src/Pump.java", &broken)]);
        assert_ne!(report.changed_files[0].status, FileAnalysisStatus::Analyzed);
        assert!(!report.selection_complete);
    }
}
