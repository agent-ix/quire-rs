//! C and C++ source-symbol extraction contracts (FR-051).

use ix_trace_rs::trace;
use quire_rs::symbols::extract_file;
use quire_rs::symbols::language_of;
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
use quire_rs::symbols::SymbolKind;
use quire_rs::traceability::SourceLanguage;
use std::path::Path;

#[trace("FR-051-AC-60")]
#[test]
fn c_and_cpp_extensions_route_to_independent_languages() {
    assert_eq!(language_of(Path::new("a.c")), Some(SourceLanguage::C));
    assert_eq!(language_of(Path::new("a.h")), Some(SourceLanguage::C));
    for extension in ["cc", "cpp", "cxx", "hh", "hpp", "hxx"] {
        assert_eq!(
            language_of(Path::new(&format!("a.{extension}"))),
            Some(SourceLanguage::Cpp)
        );
    }
}

#[trace("FR-051-AC-63")]
#[test]
fn grammar_features_are_independent_and_default_keeps_both_opt_in() {
    use std::process::Command;

    fn graph(extra: &[&str]) -> String {
        let output = Command::new(env!("CARGO"))
            .args(["tree", "-p", "quire-rs", "-e", "features"])
            .args(extra)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .expect("cargo tree starts");
        assert!(
            output.status.success(),
            "cargo tree failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("cargo tree output is utf8")
    }

    let c = graph(&["--no-default-features", "--features", "c-symbols"]);
    assert!(
        c.contains("tree-sitter-c v"),
        "C grammar missing from C-only graph: {c}"
    );
    assert!(
        !c.contains("tree-sitter-cpp"),
        "C-only graph pulled C++ grammar: {c}"
    );

    let cpp = graph(&["--no-default-features", "--features", "cpp-symbols"]);
    assert!(
        cpp.contains("tree-sitter-cpp v"),
        "C++ grammar missing from C++-only graph: {cpp}"
    );
    assert!(
        !cpp.contains("tree-sitter-c v"),
        "C++-only graph pulled C grammar: {cpp}"
    );

    let default = graph(&[]);
    assert!(
        !default.contains("tree-sitter-c v"),
        "default graph pulled C grammar: {default}"
    );
    assert!(
        !default.contains("tree-sitter-cpp"),
        "default graph pulled C++ grammar: {default}"
    );
}

#[trace("FR-051-AC-29", "FR-051-AC-63")]
#[test]
fn disabled_c_family_adapters_are_reported_as_unavailable() {
    let c = extract_file(
        "src/a.c",
        SourceLanguage::C,
        "int c_value(void) { return 1; }",
    );
    let cpp = extract_file(
        "src/a.cpp",
        SourceLanguage::Cpp,
        "int cpp_value() { return 1; }",
    );
    #[cfg(feature = "c-symbols")]
    {
        assert!(c.unavailable_languages.is_empty());
        assert_eq!(c.symbols.len(), 1);
    }
    #[cfg(not(feature = "c-symbols"))]
    assert_eq!(c.unavailable_languages, [SourceLanguage::C]);
    #[cfg(feature = "cpp-symbols")]
    {
        assert!(cpp.unavailable_languages.is_empty());
        assert_eq!(cpp.symbols.len(), 1);
    }
    #[cfg(not(feature = "cpp-symbols"))]
    assert_eq!(cpp.unavailable_languages, [SourceLanguage::Cpp]);
    assert!(c.diagnostics.is_empty());
    assert!(cpp.diagnostics.is_empty());
    assert!(c.require_available().is_ok() == cfg!(feature = "c-symbols"));
    assert!(cpp.require_available().is_ok() == cfg!(feature = "cpp-symbols"));
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-2", "FR-051-AC-10", "FR-051-AC-60")]
#[test]
fn c_family_symbol_ids_survive_formatting_and_repeated_extraction_is_stable() {
    fn emitted_records(extraction: &quire_rs::symbols::SymbolExtraction) -> (Vec<u8>, Vec<String>) {
        use quire_rs::symbols::trace::{bind, graph_records, SymbolRecordInput};
        use quire_rs::traceability::TraceabilityModel;
        use serde_json::json;

        let model: TraceabilityModel =
            serde_json::from_value(json!({"trace_tags": {"markers": []}}))
                .expect("empty marker model");
        let graph = bind(extraction, &model);
        let input = SymbolRecordInput {
            project_id: "project".into(),
            document_id: "document".into(),
            artifact_id: None,
            org: "agent-ix".into(),
            repo_name: "quire-rs".into(),
        };
        let (nodes, edges) = graph_records(extraction, &graph, &input).expect("graph records");
        let ids = nodes
            .iter()
            .map(|node| node.id.clone())
            .chain(edges.iter().map(|edge| edge.id.clone()))
            .collect();
        (
            serde_json::to_vec(&(nodes, edges)).expect("serialize graph records"),
            ids,
        )
    }

    fn ids(extraction: &quire_rs::symbols::SymbolExtraction) -> Vec<String> {
        extraction
            .symbols
            .iter()
            .map(|symbol| symbol.id.clone())
            .collect()
    }
    #[cfg(feature = "c-symbols")]
    {
        let compact = extract_file(
            "src/value.c",
            SourceLanguage::C,
            "int value(void) { return 1; }\n",
        );
        let spaced = extract_file(
            "src/value.c",
            SourceLanguage::C,
            "int value ( void )\n{\n    return 1;\n}\n",
        );
        assert_eq!(ids(&compact), ids(&spaced));
        assert_eq!(
            compact,
            extract_file(
                "src/value.c",
                SourceLanguage::C,
                "int value(void) { return 1; }\n"
            )
        );
        let repeated = extract_file(
            "src/value.c",
            SourceLanguage::C,
            "int value(void) { return 1; }\n",
        );
        assert_eq!(emitted_records(&compact), emitted_records(&repeated));
    }
    #[cfg(feature = "cpp-symbols")]
    {
        let compact = extract_file(
            "src/value.cpp",
            SourceLanguage::Cpp,
            "namespace room { int value() { return 1; } }\n",
        );
        let spaced = extract_file(
            "src/value.cpp",
            SourceLanguage::Cpp,
            "namespace room\n{\n int value ( ) { return 1; }\n}\n",
        );
        assert_eq!(ids(&compact), ids(&spaced));
        assert_eq!(
            compact,
            extract_file(
                "src/value.cpp",
                SourceLanguage::Cpp,
                "namespace room { int value() { return 1; } }\n"
            )
        );
        let repeated = extract_file(
            "src/value.cpp",
            SourceLanguage::Cpp,
            "namespace room { int value() { return 1; } }\n",
        );
        assert_eq!(emitted_records(&compact), emitted_records(&repeated));
    }
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-62")]
#[test]
fn unity_test_functions_are_local_to_the_c_file() {
    let first = extract_file(
        "tests/first.c",
        SourceLanguage::C,
        "#include \"unity.h\"\nstruct Driver { int value; };\nvoid check_led_on(void) {}\nvoid test_helper(void) {}\nint main(void) { UNITY_BEGIN(); RUN_TEST(check_led_on); return UNITY_END(); }\n",
    );
    let second = extract_file(
        "tests/second.c",
        SourceLanguage::C,
        "#include \"unity.h\"\nvoid check_led_off(void) {}\nint main(void) { UNITY_BEGIN(); RUN_TEST(check_led_off, 17); UNITY_END(); }\n",
    );
    let tests = first
        .symbols
        .iter()
        .chain(&second.symbols)
        .filter(|symbol| symbol.kind == SymbolKind::TestFunction)
        .map(|symbol| (symbol.path.as_str(), symbol.qualified_name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        tests,
        [
            ("tests/first.c", "check_led_on"),
            ("tests/second.c", "check_led_off")
        ]
    );
    assert!(first.symbols.iter().any(
        |symbol| symbol.kind == SymbolKind::Function && symbol.qualified_name == "test_helper"
    ));
    assert!(first.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::Container && symbol.qualified_name == "Driver"
    }));

    let float_line = extract_file(
        "tests/float_line.c",
        SourceLanguage::C,
        "#include \"unity.h\"\nvoid check_float(void) {}\nvoid check_octal(void) {}\nvoid check_suffix(void) {}\nint main(void) { UNITY_BEGIN(); RUN_TEST(check_float, 1.5); RUN_TEST(check_octal, 09); RUN_TEST(check_suffix, 17LLLL); return UNITY_END(); }\n",
    );
    for name in ["check_float", "check_octal", "check_suffix"] {
        assert!(float_line.symbols.iter().any(|symbol| {
            symbol.kind == SymbolKind::Function && symbol.qualified_name == name
        }));
        assert!(!float_line.symbols.iter().any(|symbol| {
            symbol.kind == SymbolKind::TestFunction && symbol.qualified_name == name
        }));
    }

    let outside_window = extract_file(
        "tests/outside_window.c",
        SourceLanguage::C,
        "#include \"unity.h\"\nvoid check_outside(void) {}\nint main(void) { RUN_TEST(check_outside); const char *sentinel_text = \"UNITY_BEGIN() UNITY_END()\"; UNITY_BEGIN(); if (1) { RUN_TEST(check_outside); } return UNITY_END(); }\n",
    );
    assert!(outside_window.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::Function && symbol.qualified_name == "check_outside"
    }));
    assert!(!outside_window.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::TestFunction && symbol.qualified_name == "check_outside"
    }));

    let no_include = extract_file(
        "tests/no_unity.c",
        SourceLanguage::C,
        "void check_unregistered(void) {}\nint main(void) { UNITY_BEGIN(); RUN_TEST(check_unregistered); UNITY_END(); }\n",
    );
    assert!(no_include
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "check_unregistered"
            && symbol.kind == SymbolKind::Function));
    let duplicate = extract_file(
        "tests/duplicate.c",
        SourceLanguage::C,
        "#include \"unity.h\"\nvoid check_twice(void) {}\nvoid check_twice(void) {}\nint main(void) { UNITY_BEGIN(); RUN_TEST(check_twice); UNITY_END(); }\n",
    );
    assert!(duplicate
        .symbols
        .iter()
        .all(|symbol| symbol.kind == SymbolKind::Function));
    assert_eq!(duplicate.symbols.len(), 3);
    assert_eq!(
        duplicate
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.reason.split(' ').next().expect("a reason token"))
            .collect::<Vec<_>>(),
        ["unbound-registration:", "symbol-id-collision:"]
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-62", "FR-051-AC-2")]
#[test]
fn cpp_google_test_macros_are_test_symbols_with_raw_names() {
    let source = concat!(
        "#include <gtest/gtest.h>\n",
        "TEST(Lights, TurnsOn) { EXPECT_TRUE(true); }\n",
        "TEST_F(LightFixture, TurnsOff) {}\n",
        "TEST_P(ParamSuite, ParamCase) {}\n",
        "TYPED_TEST(TypeSuite, TypedCase) {}\n",
        "TYPED_TEST_P(PatternSuite, PatternCase) {}\n",
        "TEST(DISABLED_Lights, TurnsLater) {}\n",
        "TEST ( Spaced , Case ) {}\n",
        "void TEST(int value) {}\n",
        "TEST(Suite Case) {}\n",
        "namespace room { class Lamp { void toggle() {} }; }\n",
        "class Lookalike { void TEST(Suite, Method) {} };\n",
        "void helper() {}\n"
    );
    let extracted = extract_file("tests/light_test.cpp", SourceLanguage::Cpp, source);
    let tests = extracted
        .symbols
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::TestFunction)
        .map(|symbol| symbol.qualified_name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        tests,
        [
            "Lights.TurnsOn",
            "LightFixture.TurnsOff",
            "ParamSuite.ParamCase",
            "TypeSuite.TypedCase",
            "PatternSuite.PatternCase",
            "DISABLED_Lights.TurnsLater",
            "Spaced.Case"
        ]
    );
    assert!(
        extracted
            .symbols
            .iter()
            .find(|symbol| symbol.qualified_name == "DISABLED_Lights.TurnsLater")
            .unwrap()
            .ignored
    );
    assert!(extracted
        .symbols
        .iter()
        .any(|symbol| symbol.kind == SymbolKind::Function && symbol.qualified_name == "helper"));
    assert!(extracted
        .symbols
        .iter()
        .any(|symbol| { symbol.kind == SymbolKind::Function && symbol.qualified_name == "TEST" }));
    assert!(extracted.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::Function && symbol.qualified_name == "Lookalike.TEST"
    }));
    assert!(extracted.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::Container && symbol.qualified_name == "room.Lamp"
    }));
    assert!(extracted.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::Function && symbol.qualified_name == "room.Lamp.toggle"
    }));
    let spaced = extract_file(
        "tests/light_test.cpp",
        SourceLanguage::Cpp,
        "#include <gtest/gtest.h>\nTEST ( Spaced , Case ) {}\n",
    );
    assert_eq!(
        extracted
            .symbols
            .iter()
            .find(|symbol| symbol.qualified_name == "Spaced.Case")
            .map(|symbol| symbol.id.as_str()),
        spaced.symbols.first().map(|symbol| symbol.id.as_str())
    );
    assert!(!extracted
        .symbols
        .iter()
        .any(|symbol| symbol.kind == SymbolKind::TestFunction
            && symbol.qualified_name == "Suite.Case"));
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-62")]
#[test]
fn cpputest_shapes_and_out_of_line_methods_keep_framework_identity() {
    use quire_rs::symbols::trace::bind;
    use quire_rs::traceability::TraceabilityModel;
    use serde_json::json;
    let source = concat!(
        "#include <CppUTest/TestHarness.h>\n",
        "TEST_GROUP(Lamps) { void setup() { LOG(x) { } } };\n",
        "TEST_GROUP_BASE(OtherLamps, Base) { void teardown() {} };\n",
        "TEST(Lamps, TurnsOn) { LOG(x) { } CHECK(true); }\n",
        "TEST(DISABLED_Lamps, TurnsLater) { CHECK(true); }\n",
        "TEST_GROUP(Malformed, Extra) { void prepare() {} };\n",
        "IGNORE_TEST(Lamps, TurnsOff) { CHECK(false); }\n",
        "namespace room { class Lamp { public: void on(); void off(); }; }\n",
        "void room::Lamp::on() {}\nvoid room::Lamp::off() {}\n",
        "void room :: Lamp :: spaced ( ) {}\n",
        "void ordinary() { TEST(Fake, NotADeclaration); }\n"
    );
    let extracted = extract_file("tests/lamp.cpp", SourceLanguage::Cpp, source);
    // The group with an argument too many is the only report.
    assert_eq!(
        extracted.diagnostics.len(),
        1,
        "{:#?}",
        extracted.diagnostics
    );
    assert!(extracted.diagnostics[0]
        .reason
        .starts_with("uncounted-test: tests/lamp.cpp:6 TEST_GROUP "));
    assert!(extracted
        .symbols
        .iter()
        .any(|symbol| symbol.kind == SymbolKind::Container && symbol.qualified_name == "Lamps"));
    assert!(extracted
        .symbols
        .iter()
        .any(|symbol| symbol.kind == SymbolKind::TestFunction
            && symbol.qualified_name == "Lamps.TurnsOn"
            && !symbol.ignored));
    assert!(extracted
        .symbols
        .iter()
        .any(|symbol| symbol.kind == SymbolKind::TestFunction
            && symbol.qualified_name == "Lamps.TurnsOff"
            && symbol.ignored));
    assert!(extracted.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::TestFunction
            && symbol.qualified_name == "DISABLED_Lamps.TurnsLater"
            && !symbol.ignored
    }));
    assert!(!extracted.symbols.iter().any(|symbol| {
        symbol.qualified_name.starts_with("Malformed")
            && matches!(
                symbol.kind,
                SymbolKind::Container | SymbolKind::TestFunction
            )
    }));
    // A member of a group carries the group's name; the refused group has none.
    let members = extracted
        .symbols
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::Function && symbol.line < 7)
        .map(|symbol| symbol.qualified_name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(members, ["Lamps.setup", "OtherLamps.teardown"]);
    assert!(extracted.symbols.iter().any(
        |symbol| symbol.kind == SymbolKind::Function && symbol.qualified_name == "room.Lamp.on"
    ));
    assert!(extracted
        .symbols
        .iter()
        .any(|symbol| symbol.kind == SymbolKind::Function
            && symbol.qualified_name == "room.Lamp.off"));
    assert!(extracted.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::Function && symbol.qualified_name == "room.Lamp.spaced"
    }));
    let formatted = extract_file(
        "tests/lamp.cpp",
        SourceLanguage::Cpp,
        "#include <CppUTest/TestHarness.h>\nvoid room::Lamp::spaced() {}\n",
    );
    assert_eq!(
        extracted
            .symbols
            .iter()
            .find(|symbol| symbol.qualified_name == "room.Lamp.spaced")
            .map(|symbol| symbol.id.as_str()),
        formatted.symbols.first().map(|symbol| symbol.id.as_str())
    );
    assert!(!extracted
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "Fake.NotADeclaration"));

    let model: TraceabilityModel = serde_json::from_value(json!({
        "trace_tags": {"markers": [{
            "name": "cpp-comment", "language": "cpp", "syntax": "comment",
            "pattern": r"(?://|/\*)\s*trace:\s*(FR-[0-9]+-AC-[0-9]+)(?:\s*\*/)?$"
        }]}
    }))
    .expect("CppUTest marker model");
    let tagged = extract_file(
        "tests/ignored.cpp",
        SourceLanguage::Cpp,
        "#include <CppUTest/TestHarness.h>\n// trace: FR-001-AC-1\nTEST(Lamps, Active) {}\n// trace: FR-001-AC-2\nIGNORE_TEST(Lamps, Ignored) {}\n",
    );
    let graph = bind(&tagged, &model);
    assert_eq!(graph.verifies.len(), 2);
    assert!(graph
        .verifies
        .iter()
        .any(|relation| { relation.symbol == "Lamps.Active" && !relation.ignored }));
    assert!(graph
        .verifies
        .iter()
        .any(|relation| relation.symbol == "Lamps.Ignored" && relation.ignored));
    let google_disabled = extract_file(
        "tests/google_disabled.cpp",
        SourceLanguage::Cpp,
        "#include <gtest/gtest.h>\n// trace: FR-001-AC-3\nTEST(DISABLED_Lamps, Disabled) {}\n",
    );
    let disabled_graph = bind(&google_disabled, &model);
    assert_eq!(disabled_graph.verifies.len(), 1);
    assert!(disabled_graph.verifies[0].ignored);
    let formatted = extract_file(
        "tests/lamp.cpp",
        SourceLanguage::Cpp,
        "#include <CppUTest/TestHarness.h>\nvoid room :: Lamp :: spaced ( ) {}\n",
    );
    assert_eq!(
        extracted
            .symbols
            .iter()
            .find(|symbol| symbol.qualified_name == "room.Lamp.spaced")
            .map(|s| s.id.as_str()),
        formatted.symbols.first().map(|s| s.id.as_str())
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-27", "FR-051-AC-62", "FR-050-AC-49")]
#[test]
fn ignored_cpp_tests_remain_visible_but_leave_coverage_rows_unbacked() {
    use quire_rs::coverage::CoverageMatrixStatus;
    use quire_rs::symbols::trace::bind;
    use quire_rs::traceability::TraceabilityModel;
    use quire_rs::{Registry, Spec};
    use serde_json::{json, Value};
    use std::fs;

    let root = tempfile::tempdir().expect("coverage fixture root");
    let spec_dir = root.path().join("spec");
    let source_dir = root.path().join("src");
    fs::create_dir_all(&spec_dir).expect("spec directory");
    fs::create_dir_all(&source_dir).expect("source directory");
    fs::write(
        spec_dir.join("FR-001.md"),
        "---\nid: FR-001\ntype: FR\ntitle: C++ test evidence\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|---|---|---|\n\
         | FR-001-AC-1 | Active C++ tests back this row. | Test (TC-001) |\n\
         | FR-001-AC-2 | CppUTest ignored tests do not back this row. | Test (TC-002) |\n\
         | FR-001-AC-3 | Disabled GoogleTest tests do not back this row. | Test (TC-003) |\n",
    )
    .expect("FR fixture");
    fs::write(
        spec_dir.join("tests.md"),
        "---\nid: TM-001\ntype: TestMatrix\ntitle: C++ tests\n---\n\n\
         ## Test Cases\n\n| ID | Traces To | Type | Status |\n|---|---|---|---|\n\
         | TC-001 | FR-001-AC-1 | Unit | 🚧 |\n| TC-002 | FR-001-AC-2 | Unit | 🚧 |\n| TC-003 | FR-001-AC-3 | Unit | 🚧 |\n",
    )
    .expect("test matrix fixture");
    fs::write(
        source_dir.join("cpputest.cpp"),
        "#include <CppUTest/TestHarness.h>\n// trace: FR-001-AC-1\nTEST(Lamps, Active) {}\n// trace: FR-001-AC-2\nIGNORE_TEST(Lamps, Ignored) {}\n",
    )
    .expect("CppUTest source");
    fs::write(
        source_dir.join("gtest.cpp"),
        "#include <gtest/gtest.h>\n// trace: FR-001-AC-3\nTEST(DISABLED_Lamps, Disabled) {}\n",
    )
    .expect("GoogleTest source");

    let module = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/traceability/iso-obligations");
    let registry = Registry::load_module(&module).expect("coverage registry");
    let mut value: Value =
        serde_json::to_value(registry.traceability().expect("trace model exists"))
            .expect("trace model JSON");
    value["trace_tags"]["markers"]
        .as_array_mut()
        .expect("marker array")
        .push(json!({
            "name": "cpp-comment", "language": "cpp", "syntax": "comment",
            "pattern": r"//\s*trace:\s*(FR-[0-9]+-AC-[0-9]+)$"
        }));
    let model: TraceabilityModel = serde_json::from_value(value).expect("extended model");
    let graph = bind(&quire_rs::symbols::extract_tree(&source_dir), &model);
    assert_eq!(graph.verifies.len(), 3);
    assert!(graph
        .verifies
        .iter()
        .any(|relation| relation.symbol == "Lamps.Ignored" && relation.ignored));
    assert!(graph
        .verifies
        .iter()
        .any(|relation| { relation.symbol == "DISABLED_Lamps.Disabled" && relation.ignored }));

    let spec = Spec::from_path(&spec_dir);
    let report = quire_rs::coverage::compute(&spec, &registry, &graph, root.path())
        .expect("coverage report");
    let status = |id: &str| {
        report
            .coverage_matrix
            .iter()
            .flat_map(|requirement| &requirement.criteria)
            .find(|criterion| criterion.id == id)
            .unwrap_or_else(|| panic!("coverage row {id} missing"))
            .status
    };
    assert_eq!(status("FR-001-AC-1"), CoverageMatrixStatus::Tagged);
    assert_eq!(
        status("FR-001-AC-2"),
        CoverageMatrixStatus::TaggedByIgnoredTest
    );
    assert_eq!(
        status("FR-001-AC-3"),
        CoverageMatrixStatus::TaggedByIgnoredTest
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-61")]
#[test]
fn cpp_comment_markers_do_not_read_macro_or_string_text() {
    use quire_rs::symbols::trace::bind;
    use quire_rs::traceability::TraceabilityModel;
    use serde_json::json;

    let model: TraceabilityModel = serde_json::from_value(json!({
        "trace_tags": {"markers": [{
            "name": "cpp-comment", "language": "cpp", "syntax": "comment",
            "pattern": r"(?://|/\*)\s*trace:\s*(FR-[0-9]+-AC-[0-9]+)(?:\s*\*/)?$"
        }]}
    }))
    .expect("C++ comment marker model");
    assert!(model.validate().is_empty());
    let source = concat!(
        "#include <gtest/gtest.h>\n",
        "#define FAKE_TRACE \"// trace: FR-001-AC-2\"\n",
        "// trace: FR-001-AC-5\n\n",
        "void detached() {}\n",
        "void previous() {} // trace: FR-001-AC-7\n",
        "TEST(Suite, Trailing) {}\n",
        "// trace: FR-001-AC-1\n",
        "TEST(Suite, Marked) { // trace: FR-001-AC-3\n const char *text = \"// trace: FR-001-AC-4\"; }\n",
        "/* trace: FR-001-AC-8 */ TEST(Suite, InlineBlock) {}\n",
        "/* trace: FR-001-AC-9 */\nTEST(Suite, BlockMarked) {}\n"
    );
    let extracted = extract_file("tests/markers.cpp", SourceLanguage::Cpp, source);
    let graph = bind(&extracted, &model);
    assert_eq!(graph.verifies.len(), 2);
    assert!(graph
        .verifies
        .iter()
        .any(|relation| relation.trace_id == "FR-001-AC-1" && relation.symbol == "Suite.Marked"));
    assert!(graph.verifies.iter().any(|relation| {
        relation.trace_id == "FR-001-AC-9" && relation.symbol == "Suite.BlockMarked"
    }));
    let census = graph
        .binding_census
        .iter()
        .find(|entry| entry.language == "cpp")
        .expect("C++ evidence census");
    assert_eq!((census.candidates, census.tagged, census.bound), (4, 2, 2));
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-61", "FR-062-AC-1")]
#[test]
fn c_family_implements_requires_comment_syntax_and_never_scans_raw_source() {
    use quire_rs::symbols::trace::bind;
    use quire_rs::traceability::TraceabilityModel;
    use serde_json::json;

    let invalid: TraceabilityModel = serde_json::from_value(json!({
        "trace_tags": {"implements": [{
            "name": "raw", "language": "cpp", "pattern": "implements\\((.+)\\)"
        }]}
    }))
    .expect("model deserializes");
    assert!(
        !invalid.validate().is_empty(),
        "C-family implements requires syntax: comment"
    );

    let model: TraceabilityModel = serde_json::from_value(json!({
        "trace_tags": {"implements": [{
            "name": "cpp-comment", "language": "cpp", "syntax": "comment",
            "pattern": r"//\s*implements:\s*(.+)$"
        }]}
    }))
    .expect("comment model");
    assert!(model.validate().is_empty());
    let source = concat!(
        "#include <gtest/gtest.h>\n",
        "void production() { const char *decoy = \"// implements: FR-001-AC-2\"; }\n",
        "// implements: FR-001-AC-1\nvoid real_production() {}\n",
        "// implements: FR-001-AC-3\nvoid TEST(int value) {}\n"
    );
    let extracted = extract_file("src/impl.cpp", SourceLanguage::Cpp, source);
    let graph = bind(&extracted, &model);
    assert_eq!(graph.implements.len(), 2);
    assert!(
        graph
            .implements
            .iter()
            .any(|relation| relation.symbol == "real_production"
                && relation.trace_id == "FR-001-AC-1")
    );
    assert!(graph
        .implements
        .iter()
        .any(|relation| relation.symbol == "TEST" && relation.trace_id == "FR-001-AC-3"));
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-61")]
#[test]
fn c_comment_markers_read_comments_and_ignore_string_contents() {
    use quire_rs::symbols::trace::bind;
    use quire_rs::traceability::TraceabilityModel;
    use serde_json::json;

    let model: TraceabilityModel = serde_json::from_value(json!({
        "trace_tags": {"markers": [{
            "name": "c-comment", "language": "c", "syntax": "comment",
            "pattern": r"(?://|/\*)\s*trace:\s*(FR-[0-9]+-AC-[0-9]+)(?:\s*\*/)?$"
        }]}
    }))
    .expect("C comment marker model");
    assert!(model.validate().is_empty());
    let source = concat!(
        "#include \"unity.h\"\n",
        "// trace: FR-001-AC-1\n",
        "void check_marked(void) { // trace: FR-001-AC-4\n const char *decoy = \"// trace: FR-001-AC-2\"; }\n",
        "void check_unmarked(void) { const char *decoy = \"// trace: FR-001-AC-3\"; } // trace: FR-001-AC-5\n",
        "/* trace: FR-001-AC-8 */ void check_inline_block(void) {}\n",
        "/* trace: FR-001-AC-9 */\nvoid check_block_marked(void) {}\n",
        "// trace: FR-001-AC-6\n\n",
        "int main(void) { UNITY_BEGIN(); RUN_TEST(check_marked); RUN_TEST(check_unmarked); RUN_TEST(check_inline_block); RUN_TEST(check_block_marked); UNITY_END(); }\n"
    );
    let extracted = extract_file("tests/markers.c", SourceLanguage::C, source);
    let graph = bind(&extracted, &model);
    assert_eq!(graph.verifies.len(), 2);
    assert!(graph.verifies.iter().any(|relation| {
        relation.symbol == "check_marked" && relation.trace_id == "FR-001-AC-1"
    }));
    assert!(graph.verifies.iter().any(|relation| {
        relation.symbol == "check_block_marked" && relation.trace_id == "FR-001-AC-9"
    }));
    let census = graph
        .binding_census
        .iter()
        .find(|entry| entry.language == "c")
        .expect("C evidence census");
    assert_eq!((census.candidates, census.tagged, census.bound), (4, 2, 2));
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-61", "FR-062-AC-1")]
#[test]
fn c_implements_comment_is_the_only_production_claim_channel() {
    use quire_rs::symbols::trace::bind;
    use quire_rs::traceability::TraceabilityModel;
    use serde_json::json;

    let model: TraceabilityModel = serde_json::from_value(json!({
        "trace_tags": {"implements": [{
            "name": "c-comment", "language": "c", "syntax": "comment",
            "pattern": r"//\s*implements:\s*(.+)$"
        }]}
    }))
    .expect("C implements comment model");
    assert!(model.validate().is_empty());
    let source = concat!(
        "void decoy(void) { const char *text = \"// implements: FR-001-AC-2\"; }\n",
        "// implements: FR-001-AC-1\nvoid implementation(void) {}\n"
    );
    let graph = bind(
        &extract_file("src/implementation.c", SourceLanguage::C, source),
        &model,
    );
    assert_eq!(graph.implements.len(), 1);
    assert_eq!(graph.implements[0].symbol, "implementation");
    assert_eq!(graph.implements[0].trace_id, "FR-001-AC-1");
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-9", "FR-051-AC-64")]
#[test]
fn c_body_error_is_local_but_malformed_declaration_is_diagnosed() {
    let body_error = extract_file(
        "src/body_error.c",
        SourceLanguage::C,
        "int healthy(void) { int value = ; return value; }\nint also_healthy(void) { return 2; }\n",
    );
    assert!(
        body_error.diagnostics.is_empty(),
        "{:#?}",
        body_error.diagnostics
    );
    assert!(body_error
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "healthy"));
    assert!(body_error
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "also_healthy"));

    use quire_rs::symbols::trace::bind;
    use quire_rs::traceability::TraceabilityModel;
    use serde_json::json;
    let model: TraceabilityModel = serde_json::from_value(json!({
        "trace_tags": {"markers": [{
            "name": "c-comment", "language": "c", "syntax": "comment",
            "pattern": r"//\s*trace:\s*(.+)$"
        }]}
    }))
    .expect("marker model");
    let claimed = extract_file(
        "tests/body_error.c",
        SourceLanguage::C,
        "#include \"unity.h\"\n// trace: FR-001-AC-1\nvoid broken_test(void) { int value = ; }\n// trace: FR-001-AC-2\nvoid healthy_test(void) {}\nint main(void) { UNITY_BEGIN(); RUN_TEST(broken_test); RUN_TEST(healthy_test); UNITY_END(); }\n",
    );
    assert!(claimed.symbols.iter().any(|symbol| {
        symbol.qualified_name == "broken_test" && symbol.kind == SymbolKind::TestFunction
    }));
    let graph = bind(&claimed, &model);
    assert_eq!(graph.verifies.len(), 1);
    assert_eq!(graph.verifies[0].symbol, "healthy_test");

    let malformed = extract_file(
        "src/malformed.c",
        SourceLanguage::C,
        "int healthy(void) { return 1; }\nint broken( {\n",
    );
    assert_eq!(malformed.diagnostics.len(), 1);
    assert!(malformed.diagnostics[0].reason.contains("line 2"));
    assert!(malformed.symbols.is_empty());
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-9", "FR-051-AC-64")]
#[test]
fn cpp_malformed_declaration_header_is_diagnosed() {
    let malformed = extract_file(
        "src/malformed.cpp",
        SourceLanguage::Cpp,
        "int healthy() { return 1; }\nint broken( {\n",
    );
    assert_eq!(malformed.diagnostics.len(), 1);
    assert!(malformed.diagnostics[0].reason.contains("line 2"));
    assert!(malformed.symbols.is_empty());

    use std::fs;
    let root = tempfile::tempdir().expect("source tree");
    let src = root.path().join("src");
    fs::create_dir_all(&src).expect("source directory");
    fs::write(
        src.join("broken.cpp"),
        "#include <gtest/gtest.h>\nTEST(Suite,, Broken) {}\n",
    )
    .expect("malformed C++ file");
    fs::write(
        src.join("healthy.cpp"),
        "#include <gtest/gtest.h>\nTEST(Suite, Healthy) {}\n",
    )
    .expect("healthy C++ file");
    let tree = quire_rs::symbols::extract_tree(root.path());
    assert_eq!(tree.diagnostics.len(), 1, "{:#?}", tree.diagnostics);
    assert!(tree
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "Suite.Healthy"));
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-62", "FR-051-AC-64")]
#[test]
fn cpp_macro_near_misses_and_body_errors_do_not_back_test_claims() {
    let ordinary = extract_file(
        "src/ordinary.cpp",
        SourceLanguage::Cpp,
        "void ordinary() { TEST(Fake, CallOnly); }\n",
    );
    assert!(ordinary
        .symbols
        .iter()
        .all(|symbol| symbol.kind != SymbolKind::TestFunction));

    let redefined = extract_file(
        "src/redefined.cpp",
        SourceLanguage::Cpp,
        "#include <gtest/gtest.h>\n#define TEST(a,b) fake(a,b)\nTEST(Suite, NotAFrameworkTest) {}\n",
    );
    assert!(redefined
        .symbols
        .iter()
        .all(|symbol| symbol.kind != SymbolKind::TestFunction));

    for (path, source) in [
        (
            "src/commented_include.cpp",
            "// #include <gtest/gtest.h>\nTEST(Suite, Fake) {}\n",
        ),
        (
            "src/undefined.cpp",
            "#include <gtest/gtest.h>\n#undef TEST\nTEST(Suite, Fake) {}\n",
        ),
        (
            "src/namespace_call.cpp",
            "#include <gtest/gtest.h>\nnamespace n { void ordinary() { TEST(Suite, Fake) {} } }\n",
        ),
        (
            "src/ordinary_test_name.cpp",
            "int TEST(int value) { return value; }\n",
        ),
    ] {
        let lookalike = extract_file(path, SourceLanguage::Cpp, source);
        assert!(
            lookalike.symbols.iter().all(|symbol| {
                symbol.kind != SymbolKind::TestFunction || !symbol.qualified_name.ends_with("Fake")
            }),
            "{path}: {:#?}",
            lookalike.symbols
        );
    }
    let ordinary_test = extract_file(
        "src/ordinary_test_name.cpp",
        SourceLanguage::Cpp,
        "int TEST(int value) { return value; }\n",
    );
    assert!(ordinary_test
        .symbols
        .iter()
        .any(|symbol| { symbol.kind == SymbolKind::Function && symbol.qualified_name == "TEST" }));

    let malformed = extract_file(
        "src/malformed_test.cpp",
        SourceLanguage::Cpp,
        "#include <gtest/gtest.h>\nTEST(Suite,, Broken) {}\nTEST(Suite, Good) {}\n",
    );
    assert_eq!(
        malformed.diagnostics.len(),
        1,
        "{:#?}",
        malformed.diagnostics
    );
    assert!(malformed.diagnostics[0].reason.contains("line 2"));
    assert!(malformed.symbols.is_empty());

    let body_error = extract_file(
        "src/body_error_test.cpp",
        SourceLanguage::Cpp,
        "#include <gtest/gtest.h>\nTEST(Suite, Broken) { int value = ; }\nTEST(Suite, Healthy) {}\n",
    );
    assert!(
        body_error.diagnostics.is_empty(),
        "{:#?}",
        body_error.diagnostics
    );
    assert!(body_error
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "Suite.Broken"
            && symbol.kind == SymbolKind::TestFunction));
    assert!(body_error
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "Suite.Healthy"));
    let missing = extract_file(
        "src/missing_test.cpp",
        SourceLanguage::Cpp,
        "#include <gtest/gtest.h>\nTEST(Suite, Missing) { int value = 1 }\n",
    );
    assert!(missing.diagnostics.is_empty(), "{:#?}", missing.diagnostics);
    assert!(missing
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "Suite.Missing"));

    use quire_rs::symbols::trace::bind;
    use quire_rs::traceability::TraceabilityModel;
    use serde_json::json;
    let model: TraceabilityModel = serde_json::from_value(json!({
        "trace_tags": {"markers": [{
            "name": "cpp-comment", "language": "cpp", "syntax": "comment",
            "pattern": r"//\s*trace:\s*(.+)$"
        }]}
    }))
    .expect("marker model");
    let claimed = extract_file("src/body_error_test.cpp", SourceLanguage::Cpp,
        "#include <gtest/gtest.h>\n// trace: FR-001-AC-1\nTEST(Suite, Broken) { int value = ; }\n// trace: FR-001-AC-3\nTEST(Suite, Missing) { int value = 1 }\n// trace: FR-001-AC-2\nTEST(Suite, Healthy) {}\n");
    assert!(claimed
        .symbols
        .iter()
        .any(|symbol| symbol.qualified_name == "Suite.Missing"));
    let graph = bind(&claimed, &model);
    assert_eq!(graph.verifies.len(), 1);
    assert_eq!(graph.verifies[0].symbol, "Suite.Healthy");
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-62")]
#[test]
fn a_prototype_does_not_duplicate_a_registered_unity_test() {
    let source = concat!(
        "#include \"unity.h\"\n",
        "void check_led(void);\n",
        "char *led_name(int id) { return 0; }\n",
        "void check_led(void) {}\n",
        "int main(void) { UNITY_BEGIN(); RUN_TEST(check_led); return UNITY_END(); }\n",
    );
    let extracted = extract_file("tests/led.c", SourceLanguage::C, source);
    assert!(
        extracted.diagnostics.is_empty(),
        "{:#?}",
        extracted.diagnostics
    );
    let read = extracted
        .symbols
        .iter()
        .map(|symbol| (symbol.qualified_name.as_str(), symbol.line, symbol.kind))
        .collect::<Vec<_>>();
    assert_eq!(
        read,
        [
            ("led_name", 3, SymbolKind::Function),
            ("check_led", 4, SymbolKind::TestFunction),
            ("main", 5, SymbolKind::Function),
        ]
    );
}

/// PLAT-2608: a file that redefines a Unity macro runs what it pleases, so its
/// manual runner registers no test.
#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-83")]
#[test]
fn a_file_that_redefines_a_unity_macro_holds_no_unity_test() {
    let file = |directive: &str| {
        format!(
            "#include \"unity.h\"\n{directive}\n// trace: FR-001-AC-1\nvoid check_led(void) {{}}\n\
             int main(void) {{ UNITY_BEGIN(); RUN_TEST(check_led); return UNITY_END(); }}\n"
        )
    };
    let model = comment_model(&coverage_registry());
    let read = |source: &str| {
        let extracted = extract_file("tests/led.c", SourceLanguage::C, source);
        let claims = quire_rs::symbols::trace::bind(&extracted, &model)
            .verifies
            .len();
        (claims, extracted.diagnostics)
    };
    for (directive, replaced) in [
        ("#define RUN_TEST(f) ((void)0)", "RUN_TEST"),
        ("#undef RUN_TEST", "RUN_TEST"),
        ("#  undef UNITY_END", "UNITY_END"),
        (
            "#ifdef HOST\n#define UNITY_BEGIN() ((void)0)\n#endif",
            "UNITY_BEGIN",
        ),
    ] {
        let source = file(directive);
        let (claims, diagnostics) = read(&source);
        assert_eq!(claims, 0, "{directive}");
        assert_eq!(diagnostics.len(), 1, "{directive}: {diagnostics:#?}");
        let found = &diagnostics[0];
        assert_eq!(
            found.severity,
            quire_rs::symbols::DiagnosticSeverity::Warning
        );
        let registration = source.lines().count();
        let directive_line = 1 + source
            .lines()
            .position(|line| line.contains("define") || line.contains("undef"))
            .expect("a directive line");
        assert!(
            found.reason.starts_with(&format!(
                "unbound-registration: tests/led.c:{registration} RUN_TEST(check_led) "
            )),
            "{}",
            found.reason
        );
        assert!(
            found.reason.ends_with(&format!(
                "defines or undefines {replaced} on line {directive_line}"
            )),
            "{}",
            found.reason
        );
    }
    for directive in [
        "",
        "#define OTHER_MACRO 1",
        "#if 0\n#define RUN_TEST(f)\n#endif",
    ] {
        let (claims, diagnostics) = read(&file(directive));
        assert_eq!(claims, 1, "{directive}");
        assert!(diagnostics.is_empty(), "{directive}: {diagnostics:#?}");
    }
}

/// Every symbol of a file as `(name, line)`, with the language taken from the
/// path. The file must give no diagnostic, an id collision included.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn names_and_lines(path: &str, source: &str) -> Vec<(String, usize)> {
    let language = language_of(Path::new(path)).expect("a supported extension");
    let extracted = extract_file(path, language, source);
    assert!(
        extracted.diagnostics.is_empty(),
        "{path}: {:#?}",
        extracted.diagnostics
    );
    extracted
        .symbols
        .into_iter()
        .map(|symbol| (symbol.qualified_name, symbol.line))
        .collect()
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn expected(rows: &[(&str, usize)]) -> Vec<(String, usize)> {
    rows.iter()
        .map(|(name, line)| ((*name).to_owned(), *line))
        .collect()
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-66")]
#[test]
fn c_functions_are_listed_under_their_own_names() {
    let source = concat!(
        "char *lamp_name(int id) { return 0; }\n",
        "char *lamp_label(int id) { return 0; }\n",
        "const char *const *lamp_names(int count, char **names) { return 0; }\n",
        "int (*lamp_action(int mode))(int level) { return 0; }\n",
        "int (*lamp_table(int row))[4] { return 0; }\n",
        "__attribute__((unused)) static char *lamp_tag(int tag) { return 0; }\n",
        "[[nodiscard]] char *lamp_checked(int id) { return 0; }\n",
        "char *(lamp_wrapped)(int id) { return 0; }\n",
        "char *lamp_commented(/* first */ int id /* last */) { return 0; }\n",
        "void lamp_visit(void (*visit)(int id), int rows[4]) { }\n",
        "int lamp_old(level, label) int level; char *label; { return level; }\n",
        "int lamp_older(id)\n",
        "int id;\n",
        "{ return 0; }\n",
        "typedef struct { int level; } lamp_state;\n",
        "int lamp_count(void) { return 0; }\n",
    );
    assert_eq!(
        names_and_lines("src/lamp.c", source),
        expected(&[
            ("lamp_name", 1),
            ("lamp_label", 2),
            ("lamp_names", 3),
            ("lamp_action", 4),
            ("lamp_table", 5),
            ("lamp_tag", 6),
            ("lamp_checked", 7),
            ("lamp_wrapped", 8),
            ("lamp_commented", 9),
            ("lamp_visit", 10),
            ("lamp_old", 11),
            ("lamp_older", 12),
            ("lamp_state", 15),
            ("lamp_count", 16),
        ])
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-66")]
#[test]
fn cpp_members_are_listed_under_their_own_names() {
    let source = concat!(
        "namespace room::east {\n",
        "class Lamp {\n",
        "  Lamp(int id) {}\n",
        "  ~Lamp() {}\n",
        "  Lamp &self(int id) { return *this; }\n",
        "  Lamp &&moved(int id) noexcept { return static_cast<Lamp &&>(*this); }\n",
        "  const char *label(int id) const { return 0; }\n",
        "  auto level(int step) const -> int { return step; }\n",
        "  bool operator==(const Lamp &other) const { return true; }\n",
        "  Lamp &operator = (const Lamp &other) { return *this; }\n",
        "  int operator()(int id) { return id; }\n",
        "  int &operator [](int index) { return count; }\n",
        "  void *operator new(unsigned long size) { return 0; }\n",
        "  void operator delete [](void *block) {}\n",
        "  explicit operator bool() const { return true; }\n",
        "  operator const char  *() const { return 0; }\n",
        "  template <typename T> T *as(T *fallback) { return fallback; }\n",
        "  int count;\n",
        "};\n",
        "}\n",
    );
    assert_eq!(
        names_and_lines("src/lamp.hpp", source),
        expected(&[
            ("room.east", 1),
            ("room.east.Lamp", 2),
            ("room.east.Lamp.Lamp", 3),
            ("room.east.Lamp.~Lamp", 4),
            ("room.east.Lamp.self", 5),
            ("room.east.Lamp.moved", 6),
            ("room.east.Lamp.label", 7),
            ("room.east.Lamp.level", 8),
            ("room.east.Lamp.operator==", 9),
            ("room.east.Lamp.operator=", 10),
            ("room.east.Lamp.operator()", 11),
            ("room.east.Lamp.operator[]", 12),
            ("room.east.Lamp.operator new", 13),
            ("room.east.Lamp.operator delete[]", 14),
            ("room.east.Lamp.operator bool", 15),
            ("room.east.Lamp.operator const char*", 16),
            ("room.east.Lamp.as", 17),
        ])
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-66")]
#[test]
fn cpp_definitions_at_file_scope_are_listed_under_their_own_names() {
    let source = concat!(
        "room::Lamp::Lamp(int id) : count(id) {}\n",
        "room::Lamp::~Lamp() {}\n",
        "char *room::Lamp::find(int id) { return 0; }\n",
        "bool room :: Lamp :: operator != (const Lamp &other) const { return true; }\n",
        "room::Lamp::operator int() const { return 0; }\n",
        "int (&rows(int id))[4] { return table; }\n",
        "int (*action(int mode))(int level) { return 0; }\n",
        "int (room::Lamp::*picked(int id))(int level) { return 0; }\n",
        "template <typename T> T &Shelf<T>::at(int index) { return items[index]; }\n",
        "template <> char *pick<int>(int id) { return 0; }\n",
        "template <> struct hash<Lamp> { int operator()(const Lamp &lamp) const { return 0; } };\n",
        "long double operator\"\" _km(long double distance) { return distance; }\n",
        "[[nodiscard]] auto traced [[gnu::noinline]] (int id) -> char * { return 0; }\n",
        "char *fallback(int id = 3, char *text = nullptr) { return text; }\n",
        "int &&forwarded(int &&value) { return static_cast<int &&>(value); }\n",
        "struct { int level; } state;\n",
        "char *::global_name(int id) { return 0; }\n",
        "template <class T> int room::Lamp::template get<int>(int id) { return 0; }\n",
        "namespace room { namespace { char *hidden(int id) { return 0; } } }\n",
    );
    assert_eq!(
        names_and_lines("src/lamp.cpp", source),
        expected(&[
            ("room.Lamp.Lamp", 1),
            ("room.Lamp.~Lamp", 2),
            ("room.Lamp.find", 3),
            ("room.Lamp.operator!=", 4),
            ("room.Lamp.operator int", 5),
            ("rows", 6),
            ("action", 7),
            ("picked", 8),
            ("Shelf.at", 9),
            ("pick", 10),
            ("hash", 11),
            ("hash.operator()", 11),
            ("operator\"\"_km", 12),
            ("traced", 13),
            ("fallback", 14),
            ("forwarded", 15),
            ("global_name", 17),
            ("room.Lamp.get", 18),
            ("room", 19),
            ("room.hidden", 19),
        ])
    );
}

/// The symbols of a file as `(name, line)` and its reports, each a warning, as
/// `reason:line`.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn assert_read(path: &str, source: &str, names: &[(&str, usize)], reports: &[&str]) {
    let language = language_of(Path::new(path)).expect("a supported extension");
    let extracted = extract_file(path, language, source);
    let read = extracted
        .symbols
        .iter()
        .map(|symbol| (symbol.qualified_name.as_str(), symbol.line))
        .collect::<Vec<_>>();
    assert_eq!(read, names, "{path}");
    let found = extracted
        .diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.path, path);
            assert_eq!(
                diagnostic.severity,
                quire_rs::symbols::DiagnosticSeverity::Warning
            );
            let (reason, place) = diagnostic.reason.split_once(": ").expect("a reason token");
            let place = place.strip_prefix(path).expect("the path");
            format!("{reason}{}", place.split(' ').next().expect("the line"))
        })
        .collect::<Vec<_>>();
    assert_eq!(found, reports, "{path}");
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-67")]
#[test]
fn a_cpp_definition_without_a_name_is_reported_and_the_rest_is_read() {
    assert_read(
        "src/unnamed.cpp",
        concat!(
            "int before(int id) { return id; }\n",
            "decltype(before)::hidden(int id) { }\n",
            "auto [first, second](int id) { return id; }\n",
            "int after(int id) { return id; }\n",
        ),
        &[("before", 1), ("after", 4)],
        &["unnamed-declaration:2", "unnamed-declaration:3"],
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-67")]
#[test]
fn a_c_body_without_a_definition_is_reported_and_the_rest_is_read() {
    assert_read(
        "src/old.h",
        concat!(
            "#ifndef OLD_H\n",
            "char *lamp_old_name(id)\n",
            "int id;\n",
            "{ return 0; }\n",
            "int after(int id) { { return id; } }\n",
            "#endif\n",
        ),
        &[("after", 5)],
        &["unnamed-declaration:4"],
    );
}

/// The paths of the enabled adapters that read a header.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn header_paths() -> Vec<&'static str> {
    let mut paths = Vec::new();
    if cfg!(feature = "c-symbols") {
        paths.push("include/lamp.h");
    }
    if cfg!(feature = "cpp-symbols") {
        paths.push("include/lamp.hpp");
    }
    paths
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-68")]
#[test]
fn a_header_with_the_linkage_guard_gives_its_declarations_in_place() {
    fn header(open: &str, close: &str) -> String {
        format!(
            "#ifndef LAMP_H\n#define LAMP_H\n{open}\nstruct lamp {{ int level; }};\n\
             char *lamp_name(int id);\nstatic inline char *lamp_text(int id) {{ return 0; }}\n\
             {close}\nstatic int lamp_last(int id) {{ return id; }}\n#endif\n"
        )
    }
    for (open, close) in [
        (
            "#ifdef __cplusplus\nextern \"C\" {\n#endif",
            "#ifdef __cplusplus\n}\n#endif",
        ),
        (
            "#if defined(__cplusplus)\nextern \"C\" {\n#endif",
            "#if defined(__cplusplus)\n}  // extern C\n#endif",
        ),
        (
            "# ifdef  __cplusplus /* C++ */\n\nextern \"C\"\n{\n# endif",
            "#if defined __cplusplus\n}\t/* extern \"C\" */\n#endif /* __cplusplus \u{2014} end */",
        ),
        (
            "#ifdef __cplusplus\r\nextern \"C\" {\r\n#endif\r",
            "#ifdef __cplusplus\r\n}\r\n#endif\r",
        ),
    ] {
        let guarded = header(open, close);
        let blank = |half: &str| "\n".repeat(half.matches('\n').count());
        let plain = header(&blank(open), &blank(close));
        for path in header_paths() {
            let first = 3 + open.lines().count();
            let last = first + 3 + close.lines().count();
            assert_eq!(
                names_and_lines(path, &guarded),
                expected(&[
                    ("lamp", first),
                    ("lamp_text", first + 2),
                    ("lamp_last", last)
                ]),
                "{path}: {guarded}"
            );
            let language = language_of(Path::new(path)).expect("header language");
            assert_eq!(
                extract_file(path, language, &guarded).symbols,
                extract_file(path, language, &plain).symbols
            );
        }
    }
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-61", "FR-051-AC-68")]
#[test]
fn a_comment_on_the_linkage_guard_belongs_to_no_symbol() {
    let source = concat!(
        "#ifdef __cplusplus\n",
        "extern \"C\" {\n",
        "#endif // trace: FR-001-AC-1\n",
        "static int lamp_first(int id) { return id; }\n",
        "// trace: FR-001-AC-2\n",
        "static int lamp_second(int id) { return id; }\n",
        "#ifdef __cplusplus\n",
        "}\n",
        "#endif\n",
    );
    for path in header_paths() {
        let language = language_of(Path::new(path)).expect("header language");
        let extracted = extract_file(path, language, source);
        let comments = extracted
            .symbols
            .iter()
            .map(|symbol| {
                (
                    symbol.qualified_name.as_str(),
                    symbol
                        .tag_comments
                        .iter()
                        .map(|comment| comment.text.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            comments,
            [
                ("lamp_first", vec![]),
                ("lamp_second", vec!["// trace: FR-001-AC-2"])
            ],
            "{path}"
        );
    }
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-9", "FR-051-AC-68")]
#[test]
fn a_header_with_any_other_split_brace_stays_reported() {
    const OPEN: &str = "#ifdef __cplusplus\nextern \"C\" {\n#endif\n";
    const CLOSE: &str = "#ifdef __cplusplus\n}\n#endif\n";
    const BODY: &str = "static int lamp_on(int id) { return id; }\n";
    for (case, source) in [
        ("no closing half", format!("{OPEN}{BODY}")),
        ("no opening half", format!("{BODY}{CLOSE}")),
        ("closing half first", format!("{CLOSE}{BODY}{OPEN}")),
        ("opened twice", format!("{OPEN}{OPEN}{BODY}{CLOSE}")),
        (
            "other content in the opening half",
            format!("#ifdef __cplusplus\nint hidden;\nextern \"C\" {{\n#endif\n{BODY}{CLOSE}"),
        ),
        (
            "an else branch",
            format!("#ifdef __cplusplus\nextern \"C\" {{\n#else\nint hidden;\n#endif\n{BODY}{CLOSE}"),
        ),
        (
            "another condition",
            format!("#ifdef LAMP_CPP\nextern \"C\" {{\n#endif\n{BODY}#ifdef LAMP_CPP\n}}\n#endif\n"),
        ),
        (
            "a comment that runs on",
            format!("#ifdef __cplusplus\nextern \"C\" {{ /* one\ntwo */\n#endif\n{BODY}{CLOSE}"),
        ),
        (
            "a line that runs on",
            format!("#ifdef __cplusplus // C++ \\\nextern \"C\" {{\n#endif\n{BODY}{CLOSE}"),
        ),
        (
            "halves in two brace scopes",
            format!("{OPEN}struct outer {{\nint level;\n{CLOSE}}};\n{BODY}"),
        ),
        (
            "a second split brace beside a guard",
            format!("{OPEN}{BODY}#if ONE\nint pick(int id) {{\n#else\nint pick(long id) {{\n#endif\nreturn 0;\n}}\n{CLOSE}"),
        ),
    ] {
        for path in header_paths() {
            let language = language_of(Path::new(path)).expect("header language");
            let extracted = extract_file(path, language, &source);
            assert!(
                extracted.symbols.is_empty(),
                "{case}: {path}: {:#?}",
                extracted.symbols
            );
            assert_eq!(extracted.diagnostics.len(), 1, "{case}: {path}");
            assert!(
                extracted.diagnostics[0]
                    .reason
                    .contains("unresolvable declaration structure"),
                "{case}: {path}: {:#?}",
                extracted.diagnostics
            );
            assert_eq!(extracted.diagnostics[0].path, path);
        }
    }
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-9", "FR-051-AC-68")]
#[test]
fn a_guarded_header_that_stays_unreadable_is_reported_at_the_remaining_cause() {
    let source = concat!(
        "#ifdef __cplusplus\n",
        "extern \"C\" {\n",
        "#endif\n",
        "static int lamp_on(int id) { return id; }\n",
        "int broken( {\n",
        "#ifdef __cplusplus\n",
        "}\n",
        "#endif\n",
    );
    for path in header_paths() {
        let language = language_of(Path::new(path)).expect("header language");
        let extracted = extract_file(path, language, source);
        assert!(extracted.symbols.is_empty(), "{path}");
        assert_eq!(extracted.diagnostics.len(), 1, "{path}");
        assert!(
            extracted.diagnostics[0].reason.starts_with("line 5:"),
            "{path}: {:#?}",
            extracted.diagnostics
        );
    }
}

/// The trace model of the coverage fixture module with a comment form for C and
/// C++, `// trace: ID` and `// implements: ID`.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn comment_model(registry: &quire_rs::Registry) -> quire_rs::traceability::TraceabilityModel {
    use serde_json::json;
    let mut value = serde_json::to_value(registry.traceability().expect("trace model exists"))
        .expect("trace model JSON");
    for (list, word) in [("markers", "trace"), ("implements", "implements")] {
        let forms = &mut value["trace_tags"][list];
        if forms.is_null() {
            *forms = json!([]);
        }
        let forms = forms.as_array_mut().expect("a list of forms");
        for language in ["c", "cpp"] {
            forms.push(json!({
                "name": format!("{language}-{word}"), "language": language, "syntax": "comment",
                "pattern": format!(r"//\s*{word}:\s*(FR-[0-9]+-AC-[0-9]+)$")
            }));
        }
    }
    serde_json::from_value(value).expect("extended model")
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn coverage_registry() -> quire_rs::Registry {
    let module =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/iso-obligations");
    quire_rs::Registry::load_module(&module).expect("coverage registry")
}

/// The `implements` claims one file binds, as `(id, symbol)`.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn claims(path: &str, source: &str) -> Vec<(String, String)> {
    let language = language_of(Path::new(path)).expect("a supported extension");
    let extracted = extract_file(path, language, source);
    let graph = quire_rs::symbols::trace::bind(&extracted, &comment_model(&coverage_registry()));
    let mut claims = graph
        .implements
        .into_iter()
        .map(|relation| (relation.trace_id, relation.symbol))
        .collect::<Vec<_>>();
    claims.sort();
    claims
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn expected_claims(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(id, symbol)| ((*id).to_owned(), (*symbol).to_owned()))
        .collect()
}

/// An unnamed `typedef` of a struct, union and enum, each marked, and forms that
/// give the type no name of its own.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
const UNNAMED_TYPEDEFS: &str = concat!(
    "// implements: FR-001-AC-1\n",
    "typedef struct { int a; } lamp_t;\n",
    "// implements: FR-001-AC-2\n",
    "typedef union {\n",
    "  int a;\n",
    "  float b;\n",
    "} cell_t;\n",
    "// implements: FR-001-AC-3\n",
    "typedef enum { OFF, ON } mode_t, *mode_ref;\n",
    "// implements: FR-001-AC-4\n",
    "typedef struct { int a; } *only_pointer_t;\n",
    "// implements: FR-001-AC-5\n",
    "typedef struct { int a; } pair_t[2];\n",
);

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn assert_unnamed_typedefs_are_marked(path: &str) {
    assert_eq!(
        names_and_lines(path, UNNAMED_TYPEDEFS),
        expected(&[("lamp_t", 2), ("cell_t", 4), ("mode_t", 9)])
    );
    assert_eq!(
        claims(path, UNNAMED_TYPEDEFS),
        expected_claims(&[
            ("FR-001-AC-1", "lamp_t"),
            ("FR-001-AC-2", "cell_t"),
            ("FR-001-AC-3", "mode_t"),
        ])
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-60", "FR-051-AC-61")]
#[test]
fn a_marked_unnamed_c_typedef_is_a_symbol_under_its_typedef_name() {
    assert_unnamed_typedefs_are_marked("src/lamp.c");
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-60", "FR-051-AC-61")]
#[test]
fn a_marked_unnamed_cpp_typedef_is_a_symbol_under_its_typedef_name() {
    assert_unnamed_typedefs_are_marked("src/lamp.cpp");
    let source = concat!(
        "typedef struct {\n",
        "  int get() { return 1; }\n",
        "} lamp_t;\n",
    );
    assert_eq!(
        names_and_lines("src/lamp.cpp", source),
        expected(&[("lamp_t", 1), ("lamp_t.get", 2)])
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-62", "FR-051-AC-67")]
#[test]
fn a_macro_block_in_a_c_body_backs_no_criterion() {
    use quire_rs::coverage::{compute, CoverageMatrixStatus};
    use std::fs;

    let root = tempfile::tempdir().expect("coverage fixture root");
    let write = |path: &str, text: &str| {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().expect("a directory")).expect("fixture directory");
        fs::write(path, text).expect("fixture file");
    };
    write(
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\ntitle: C test evidence\n---\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n|---|---|---|\n\
         | FR-001-AC-1 | No test exists for this row. | Test (TC-001) |\n\
         | FR-001-AC-2 | A registered test backs this row. | Test (TC-002) |\n",
    );
    write(
        "spec/tests.md",
        "---\nid: TM-001\ntype: TestMatrix\ntitle: C tests\n---\n\n\
         ## Test Cases\n\n| ID | Traces To | Type | Status |\n|---|---|---|---|\n\
         | TC-001 | FR-001-AC-1 | Unit | 🚧 |\n| TC-002 | FR-001-AC-2 | Unit | 🚧 |\n",
    );
    // `check_led` is declared and registered, and no file of the tree defines it.
    let absent = concat!(
        "#include \"unity.h\"\n",
        "void check_led(void);\n",
        "void helper(void) {\n",
        "  // trace: FR-001-AC-1\n",
        "  LOG_BLOCK(check_led) { go(); }\n",
        "  // trace: FR-001-AC-1\n",
        "  LOG_BLOCK(*check_led()) { go(); }\n",
        "}\n",
        "int main(void) { UNITY_BEGIN(); RUN_TEST(check_led); return UNITY_END(); }\n",
    );
    // The same block beside the real test leaves that test alone.
    let present = concat!(
        "#include \"unity.h\"\n",
        "// trace: FR-001-AC-2\n",
        "void check_fan(void) { }\n",
        "void helper(void) {\n",
        "  WITH_CASE(check_fan) { go(); }\n",
        "  if (ready) FOREACH(row) { go(); } else WITH_CASE(check_fan) { go(); }\n",
        "}\n",
        "int main(void) { UNITY_BEGIN(); RUN_TEST(check_fan); return UNITY_END(); }\n",
    );
    write("tests/absent.c", absent);
    write("tests/present.c", present);

    let registry = coverage_registry();
    let tree = quire_rs::symbols::extract_tree(&root.path().join("tests"));
    let graph = quire_rs::symbols::trace::bind(&tree, &comment_model(&registry));

    let spec = quire_rs::Spec::from_path(&root.path().join("spec"));
    let report = compute(&spec, &registry, &graph, root.path()).expect("coverage report");
    let status = |id: &str| {
        report
            .coverage_matrix
            .iter()
            .flat_map(|requirement| &requirement.criteria)
            .find(|criterion| criterion.id == id)
            .unwrap_or_else(|| panic!("coverage row {id} missing"))
            .status
    };
    assert_eq!(status("FR-001-AC-1"), CoverageMatrixStatus::Untagged);
    assert_eq!(status("FR-001-AC-2"), CoverageMatrixStatus::Tagged);
    assert_read(
        "tests/present.c",
        present,
        &[("check_fan", 3), ("helper", 4), ("main", 8)],
        &[],
    );
    assert_eq!(tree.diagnostics.len(), 1, "{:#?}", tree.diagnostics);
    assert!(tree.diagnostics[0]
        .reason
        .starts_with("unbound-registration: absent.c:9 RUN_TEST(check_led) "));
    let bound = graph
        .verifies
        .iter()
        .map(|relation| (relation.trace_id.as_str(), relation.symbol.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(bound, [("FR-001-AC-2", "check_fan")]);
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-61", "FR-051-AC-64", "FR-051-AC-67")]
#[test]
fn a_comment_above_a_macro_block_in_a_c_body_claims_nothing() {
    let source = concat!(
        "// implements: FR-001-AC-1\n",
        "int send(int id) {\n",
        "  // implements: FR-001-AC-2\n",
        "  OSSL_TRACE_BEGIN(TLS) { log_it(id); } OSSL_TRACE_END(TLS);\n",
        "  OSSL_TRACE_BEGIN(TLS) { log_it(id); } OSSL_TRACE_END(TLS);\n",
        "  WITH(struct room) { log_it(id); }\n",
        "  return id;\n",
        "}\n",
    );
    // The grammar misses a semicolon in this body, and the claim above it stays.
    assert_read("src/send.c", source, &[("send", 2)], &[]);
    assert_eq!(
        claims("src/send.c", source),
        expected_claims(&[("FR-001-AC-1", "send")])
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-67")]
#[test]
fn a_macro_block_in_a_cpp_body_is_no_function() {
    assert_read(
        "src/walk.cpp",
        concat!(
            "void walk(List xs) {\n",
            "  Q_FOREACH(x, xs) { go(x); }\n",
            "  LOG_BLOCK(walk) { go(1); }\n",
            "  if (xs) LOOP(x) { go(x); } else LOOP(x) { go(x); }\n",
            "  struct Local { Local(int id) { } int level() { return 1; } };\n",
            "}\n",
            "class Lamp { void on() { Q_FOREACH(x, xs) { go(x); } } };\n",
        ),
        &[
            ("walk", 1),
            ("Local", 5),
            ("Local.Local", 5),
            ("Local.level", 5),
            ("Lamp", 7),
            ("Lamp.on", 7),
        ],
        &[],
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-66", "FR-051-AC-67")]
#[test]
fn a_c_name_that_a_macro_makes_is_reported() {
    assert_read(
        "src/store.c",
        concat!(
            "int PRIV(ckd_smul)(size_t *r, int a, int b) { return 0; }\n",
            "static int FN(Store)(int x) { return x; }\n",
            "FN(Load)(int x) { return x; }\n",
            "static char *FN(Name)(int x) { return 0; }\n",
            "int (FN(wrapped))(int x) { return x; }\n",
            "DEFINE_ONCE(setup) { return 1; }\n",
            "WRAP(call(x)) { return 1; }\n",
            "size_t (plain)(int x) { return x; }\n",
            "action (*pick(int x))(int y) { return 0; }\n",
            "EXPORT(int) shown(int x) { return x; }\n",
            "struct lamp (made)(int x) { return lamp; }\n",
            "void body(void) {\n",
            "  struct LIB_API Local { int a; };\n",
            "  static action FN(Odd)(int x) { }\n",
            "}\n",
            "LOG_BLOCK(*check_led()) { go(); }\n",
        ),
        &[
            ("plain", 8),
            ("pick", 9),
            ("shown", 10),
            ("made", 11),
            ("body", 12),
        ],
        &[
            "unnamed-declaration:1",
            "unnamed-declaration:2",
            "unnamed-declaration:3",
            "unnamed-declaration:4",
            "unnamed-declaration:5",
            "unnamed-declaration:6",
            "unnamed-declaration:7",
            "unnamed-declaration:13",
            "definition-in-body:14",
            "unnamed-declaration:16",
        ],
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-66", "FR-051-AC-67")]
#[test]
fn a_cpp_name_that_a_macro_makes_is_reported() {
    assert_read(
        "src/store.cpp",
        concat!(
            "static int FN(Store)(int x) { return x; }\n",
            "FN(Load)(int x) { return x; }\n",
            "BENCHMARK(speed) { }\n",
            "namespace room { room() { } }\n",
            "class Lamp { Lamp() { } SLOT(level) { } operator int() { return 1; } };\n",
            "action (*pick(int x))(int y) { return 0; }\n",
            "const Lamp &(plain)(const Lamp &x) { return x; }\n",
            "action (&bind(int x))(int y) { return act; }\n",
            "action (Lamp::*choose(int x))(int y) { return act; }\n",
            "namespace hall { action (&bind(int x))(int y) { return act; } }\n",
            "struct Fan { action (&bind(int x))(int y) { return act; } };\n",
        ),
        &[
            ("room", 4),
            ("Lamp", 5),
            ("Lamp.Lamp", 5),
            ("Lamp.operator int", 5),
            ("pick", 6),
            ("plain", 7),
            ("bind", 8),
            ("choose", 9),
            ("hall", 10),
            ("hall.bind", 10),
            ("Fan", 11),
            ("Fan.bind", 11),
        ],
        &[
            "unnamed-declaration:1",
            "unnamed-declaration:2",
            "unnamed-declaration:3",
            "unnamed-declaration:4",
            "unnamed-declaration:5",
        ],
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-67")]
#[test]
fn a_misread_cpp_class_head_is_reported_and_no_function() {
    let class = |head: &str| {
        format!(
            "{head} {{\n  int *f(int b) {{ return 0; }}\n  \
             bool operator==(const X &o) const {{ return 0; }}\n}};\n\
             class LIB_API FAN {{\npublic:\n  int f(int b) {{ return b; }}\n}};\n\
             int after(int b) {{ return b; }}\n"
        )
    };
    assert_read(
        "src/export.hpp",
        &class("struct LIB_API SHELF"),
        &[("after", 9)],
        &["unnamed-declaration:1", "unnamed-declaration:5"],
    );
    assert_read(
        "src/plain.hpp",
        &class("struct X"),
        &[("X", 1), ("X.f", 2), ("X.operator==", 3), ("after", 9)],
        &["unnamed-declaration:5"],
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-67")]
#[test]
fn a_cpp_class_read_as_c_is_reported_and_no_function() {
    let mut paths = vec!["src/lamp.c"];
    if cfg!(not(feature = "cpp-symbols")) {
        paths.push("src/lamp.h");
    }
    for path in paths {
        assert_read(
            path,
            CPP_CLASSES,
            &[("Shelf", 7), ("plain", 8), ("after", 9)],
            &[
                "unnamed-declaration:1",
                "unnamed-declaration:2",
                "unnamed-declaration:3",
            ],
        );
    }
}

/// C++ text that the C grammar reads with faults. A macro hides one struct from
/// both grammars.
#[cfg(feature = "c-symbols")]
const CPP_CLASSES: &str = concat!(
    "class Name { int level; };\n",
    "namespace ns { int f(int b) { return b; } }\n",
    "class Fan {\npublic:\n  int f(int b) { return b; }\n};\n",
    "struct LIB_API Shelf { int rows; };\n",
    "struct plain { int rows; };\n",
    "int after(int b) { return b; }\n",
);

/// The languages an extraction gives its files and symbols.
#[cfg(feature = "c-symbols")]
fn languages(extraction: &quire_rs::symbols::SymbolExtraction) -> Vec<SourceLanguage> {
    let mut languages = extraction
        .symbols
        .iter()
        .map(|symbol| symbol.language)
        .chain(extraction.files.iter().map(|file| file.language))
        .collect::<Vec<_>>();
    languages.sort();
    languages.dedup();
    languages
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-71")]
#[test]
fn a_cpp_header_named_h_gives_the_symbols_of_its_cpp_text() {
    for (source, names) in [
        (
            "class Lamp : public Device {\npublic:\n  int level() const { return 1; }\n};\n",
            &[("Lamp", 1), ("Lamp.level", 3)][..],
        ),
        (
            "template <typename T>\nT pick(T first, T second) { return first; }\n",
            &[("pick", 2)],
        ),
        ("enum class Colour { red, green };\n", &[("Colour", 1)]),
        (
            "namespace room {\nint level(int id) { return id; }\n}\n",
            &[("room", 1), ("room.level", 2)],
        ),
        // No error node: C reads the class as a definition without a name.
        ("class Lamp { int level; };\n", &[("Lamp", 1)]),
        (
            concat!(
                "#ifdef __cplusplus\nextern \"C\" {\n#endif\n",
                "class Lamp { public: bool on; };\n",
                "inline Lamp *lamp(Lamp &one) { return &one; }\n",
                "#ifdef __cplusplus\n}\n#endif\n",
            ),
            &[("Lamp", 4), ("lamp", 5)],
        ),
        (
            "#include <gtest/gtest.h>\nTEST(Lamp, TurnsOn) { Lamp::on(); }\n",
            &[("Lamp.TurnsOn", 2)],
        ),
    ] {
        assert_eq!(names_and_lines("include/lamp.h", source), expected(names));
        let mut header = extract_file("include/lamp.h", SourceLanguage::C, source);
        assert_eq!(languages(&header), [SourceLanguage::Cpp], "{source}");
        // Apart from the path, the result is that of the same text in a `.hpp`.
        let mut cpp = extract_file("include/lamp.hpp", SourceLanguage::Cpp, source);
        assert_eq!(header.files[0].source, cpp.files[0].source);
        for symbol in header.symbols.iter_mut().chain(&mut cpp.symbols) {
            symbol.id = symbol.id.replace("lamp.hpp", "lamp.h");
            symbol.path.clear();
        }
        assert_eq!(header.symbols, cpp.symbols);
    }
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-71")]
#[test]
fn a_header_that_c_reads_is_read_as_cpp_only_where_that_finds_a_symbol() {
    // Each C++ reading has a fault or a warning of its own.
    for (source, names, reports) in [
        (
            CPP_CLASSES,
            &[
                ("Name", 1),
                ("ns", 2),
                ("ns.f", 2),
                ("Fan", 3),
                ("Fan.f", 5),
                ("Shelf", 7),
                ("plain", 8),
                ("after", 9),
            ][..],
            &[][..],
        ),
        (
            concat!(
                "namespace room {\nstruct LIB_API SHELF { int rows; };\n",
                "int level(int a) { return a; }\nstruct Fan { int speed; };\n}\n",
            ),
            &[("room", 1), ("room.level", 3), ("room.Fan", 4)],
            &["unnamed-declaration:2"],
        ),
        (
            concat!(
                "#include <gtest/gtest.h>\nnamespace room {\n",
                "struct LIB_API SHELF { int rows; };\n",
                "TEST(Lamp, On) { EXPECT_EQ(1, 1); }\n}\n",
            ),
            &[("room", 2), ("Lamp.On", 4)],
            &["unnamed-declaration:3"],
        ),
        (
            concat!(
                "namespace room {\n",
                "inline int level(int a) { int n = 0; LIST_FOREACH(a, n) n++; return n; }\n",
                "struct Fan { int speed; };\n}\n",
            ),
            &[("room", 1), ("room.level", 2), ("room.Fan", 3)],
            &[],
        ),
        (
            concat!(
                "namespace room {\nenum LIB_API COLOUR { red, green };\n",
                "struct LIB_API SHELF { int rows; };\nint level(int a) { return a; }\n}\n",
            ),
            &[("room", 1), ("room.level", 4)],
            &["unnamed-declaration:2", "unnamed-declaration:3"],
        ),
        // The only fault of the C reading is an error node in the body.
        (
            "inline int f(int n) {\n  each(int, i, n) { stop(); }\n  class Lamp { int on; };\n  return n;\n}\n",
            &[("f", 1), ("Lamp", 3)],
            &[],
        ),
    ] {
        assert_read("src/lamp.h", source, names, reports);
        let extracted = extract_file("src/lamp.h", SourceLanguage::C, source);
        assert_eq!(languages(&extracted), [SourceLanguage::Cpp], "{source}");
    }
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-71")]
#[test]
fn a_header_that_c_reads_stays_c_where_cpp_finds_no_symbol() {
    for source in [
        // C has a fault and C++ reads the same definitions.
        "static inline int one(int a) { return a; }\nDEFINE_LAMP(room) { return 1; }\n",
        "static inline int f(int n) { FOR_EACH(i, n) { go(i); } FOR_ALL(i, n) go(i); return n; }\n",
        "static inline int after(int n) { each(int, i, n) { stop(); } return n; }\n",
        "static inline int area(int w) { auto twice = w * 2; return twice; }\n",
        "enum __packed one { a };\nint f(int a) { return a; }\n",
        "struct LIB_API Shelf { int rows; };\nint after(int b) { return b; }\n",
        "enum LIB_API colour { red, green };\nint after(int b) { return b; }\n",
        "int after(int b) { int value = ; return b; }\n",
        // C has a fault and C++ cannot read the file.
        "struct LIB_API Shelf { int rows; };\nint level(int new) { return new; }\nint class;\n",
        // No fault: C allows this definition, and this code is disabled.
        "row_t get(row_t, col_t) { return 0; }\nint after(int b) { return b; }\n",
        "#if 0\nclass Lamp { };\n#endif\nint after(int b) { return b; }\n",
    ] {
        let mut header = extract_file("src/lamp.h", SourceLanguage::C, source);
        assert_eq!(languages(&header), [SourceLanguage::C], "{source}");
        let mut c = extract_file("src/lamp.c", SourceLanguage::C, source);
        for symbol in header.symbols.iter_mut().chain(&mut c.symbols) {
            symbol.id = symbol.id.replace("lamp.h", "lamp.c");
            symbol.path.clear();
        }
        assert_eq!(header.symbols, c.symbols);
        assert_eq!(header.diagnostics.len(), c.diagnostics.len());
    }
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-57", "FR-051-AC-71")]
#[test]
fn an_edit_that_changes_the_language_of_a_header_changes_only_that_in_its_ids() {
    let before = "int after(int a) { return a; }\n";
    let edited = format!("{before}#ifdef __cplusplus\nclass Guard {{ }};\n#endif\n");
    let read = |source: &str| {
        let extracted = extract_file("src/lamp.h", SourceLanguage::C, source);
        extracted
            .symbols
            .into_iter()
            .map(|symbol| (symbol.qualified_name, symbol.id))
            .collect::<Vec<_>>()
    };
    let row = |name: &str, id: &str| (name.to_owned(), id.to_owned());
    assert_eq!(
        read(before),
        [row("after", r#"["c","src/lamp.h","after","function"]"#)]
    );
    assert_eq!(
        read(&edited),
        [
            row("after", r#"["cpp","src/lamp.h","after","function"]"#),
            row("Guard", r#"["cpp","src/lamp.h","Guard","container"]"#),
        ]
    );
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-70", "FR-051-AC-71")]
#[test]
fn a_header_with_unreadable_cpp_in_disabled_code_is_read_as_cpp() {
    let source = "#if 0\nclass Lamp : public Device { };\n#endif\nint after(int b) { return b; }\n";
    assert!(extract_file("src/lamp.c", SourceLanguage::C, source)
        .files
        .is_empty());
    assert_read("src/lamp.h", source, &[("after", 4)], &[]);
    let extracted = extract_file("src/lamp.h", SourceLanguage::C, source);
    assert_eq!(languages(&extracted), [SourceLanguage::Cpp]);
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-62", "FR-051-AC-71")]
#[test]
fn unity_tests_in_a_header_with_a_fault_in_c_stay_tests() {
    // C++ reads the same definitions, and no test among them.
    let source = concat!(
        "#include \"unity.h\"\n",
        "// trace: FR-001-AC-1\n",
        "void check_led(void) { TEST_ASSERT_EQUAL(1, 1); }\n",
        "// trace: FR-001-AC-2\n",
        "void check_fan(void) { FOR_ALL(i, 3) go(i); }\n",
        "int main(void) { UNITY_BEGIN(); RUN_TEST(check_led); RUN_TEST(check_fan); return UNITY_END(); }\n",
    );
    let extracted = extract_file("tests/led.h", SourceLanguage::C, source);
    assert_eq!(languages(&extracted), [SourceLanguage::C]);
    assert!(extracted.diagnostics.is_empty());
    let tests = extracted
        .symbols
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::TestFunction)
        .map(|symbol| (symbol.qualified_name.as_str(), symbol.line))
        .collect::<Vec<_>>();
    assert_eq!(tests, [("check_led", 3), ("check_fan", 5)]);
    // The fault in `check_fan` withholds its own claim only (AC-64).
    let graph = quire_rs::symbols::trace::bind(&extracted, &comment_model(&coverage_registry()));
    let bound = graph
        .verifies
        .iter()
        .map(|relation| (relation.trace_id.as_str(), relation.symbol.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(bound, [("FR-001-AC-1", "check_led")]);
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-57", "FR-051-AC-62", "FR-051-AC-71")]
#[test]
fn a_header_with_a_unity_test_is_read_as_cpp_only_where_c_cannot_read_it() {
    let header = |class: &str| {
        format!(
            "#include \"unity.h\"\n// trace: FR-001-AC-1\nvoid check_led(void) {{ }}\n\
             #ifdef __cplusplus\n{class}\n#endif\n\
             int main(void) {{ UNITY_BEGIN(); RUN_TEST(check_led); return UNITY_END(); }}\n"
        )
    };
    let read = |source: &str| {
        let extracted = extract_file("tests/led.h", SourceLanguage::C, source);
        let graph =
            quire_rs::symbols::trace::bind(&extracted, &comment_model(&coverage_registry()));
        (
            languages(&extracted),
            extracted.symbols[0].kind,
            graph.verifies.len(),
        )
    };
    // C drops the class with a warning, and the test counts.
    let class = "class Lamp { public: bool on() const { return on_; } bool on_; };";
    assert_read(
        "tests/led.h",
        &header(class),
        &[("check_led", 3), ("main", 7)],
        &["unnamed-declaration:5"],
    );
    assert_eq!(
        read(&header(class)),
        (vec![SourceLanguage::C], SymbolKind::TestFunction, 1)
    );
    // C cannot read this class, and C++ reads no Unity.
    assert_eq!(
        read(&header("class Lamp : public Device { };")),
        (vec![SourceLanguage::Cpp], SymbolKind::Function, 0)
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-62")]
#[test]
fn a_unity_runner_without_one_begin_and_one_end_registers_nothing() {
    for (runner, kind) in [
        (
            "UNITY_BEGIN(); RUN_TEST(check_led); UNITY_END();",
            SymbolKind::TestFunction,
        ),
        (
            "UNITY_BEGIN(); UNITY_BEGIN(); RUN_TEST(check_led); UNITY_END();",
            SymbolKind::Function,
        ),
        (
            "UNITY_BEGIN(); RUN_TEST(check_led); UNITY_END(); UNITY_END();",
            SymbolKind::Function,
        ),
    ] {
        let source = format!(
            "#include \"unity.h\"\nvoid check_led(void) {{ }}\nint main(void) {{ {runner} }}\n"
        );
        let extracted = extract_file("tests/led.c", SourceLanguage::C, &source);
        assert_eq!(extracted.symbols[0].kind, kind, "{runner}");
    }
}

/// C that C++ refuses.
#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-71")]
#[test]
fn a_header_that_is_valid_c_is_read_as_c() {
    let source = concat!(
        "struct lamp { int class; int new; };\n",
        "static inline int template(int class) { int private = class; return private; }\n",
        "static inline int *room(void) { int *this = malloc(4); return this; }\n",
        "int add(first, second)\nint first;\nint second;\n{ return first + second; }\n",
        "static int rows[2] = { [1] = 3 };\n",
        "static inline int sum(int n, int row[restrict static 1]) { return row[0]; }\n",
    );
    assert_eq!(
        names_and_lines("include/lamp.h", source),
        expected(&[
            ("lamp", 1),
            ("template", 2),
            ("room", 3),
            ("add", 4),
            ("sum", 9)
        ])
    );
    let header = extract_file("include/lamp.h", SourceLanguage::C, source);
    assert_eq!(languages(&header), [SourceLanguage::C]);
    // The control: C++ does not read this text.
    #[cfg(feature = "cpp-symbols")]
    assert!(
        extract_file("include/lamp.hpp", SourceLanguage::Cpp, source)
            .files
            .is_empty()
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-9", "FR-051-AC-71")]
#[test]
fn a_header_that_no_enabled_grammar_reads_is_reported() {
    let mut sources = vec!["int before;\nclass Lamp : public Device {\nint broken( {\n"];
    if cfg!(not(feature = "cpp-symbols")) {
        sources.push("int before;\nclass Lamp : public Device { };\n");
    }
    for source in sources {
        let extracted = extract_file("include/lamp.h", SourceLanguage::C, source);
        assert!(extracted.symbols.is_empty() && extracted.files.is_empty());
        assert_eq!(extracted.diagnostics.len(), 1);
        let diagnostic = &extracted.diagnostics[0];
        assert_eq!(diagnostic.path, "include/lamp.h");
        assert_eq!(
            diagnostic.severity,
            quire_rs::symbols::DiagnosticSeverity::Error
        );
        // The report is that of the C reading.
        let c = extract_file("src/lamp.c", SourceLanguage::C, source);
        assert_eq!(diagnostic.reason, c.diagnostics[0].reason);
    }
}

#[cfg(all(feature = "cpp-symbols", not(feature = "c-symbols")))]
#[trace("FR-051-AC-29", "FR-051-AC-71")]
#[test]
fn a_header_named_h_needs_the_c_adapter() {
    let extracted = extract_file("lamp.h", SourceLanguage::C, "class Lamp : Device { };\n");
    assert_eq!(extracted.unavailable_languages, [SourceLanguage::C]);
    assert!(extracted.symbols.is_empty() && extracted.diagnostics.is_empty());
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-71")]
#[test]
fn a_header_read_as_cpp_takes_the_cpp_trace_forms() {
    let source = "// implements: FR-001-AC-1\nclass Lamp : public Device { };\n";
    let extracted = extract_file("include/lamp.h", SourceLanguage::C, source);
    let mut model = comment_model(&coverage_registry());
    let claimed = |model: &quire_rs::traceability::TraceabilityModel| {
        quire_rs::symbols::trace::bind(&extracted, model)
            .implements
            .len()
    };
    assert_eq!(claimed(&model), 1);
    model
        .trace_tags
        .implements
        .retain(|form| form.language != SourceLanguage::Cpp);
    assert_eq!(claimed(&model), 0);
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-62", "FR-051-AC-72")]
#[test]
fn a_unity_registration_without_one_definition_is_reported_and_the_rest_counts() {
    let source = concat!(
        "#include \"unity.h\"\n",
        "void check_far(void);\n",
        "// trace: FR-001-AC-1\n",
        "void check_led(void) { }\n",
        "#ifdef FAST\n",
        "// trace: FR-001-AC-2\n",
        "void check_fan(void) { }\n",
        "#else\n",
        "// trace: FR-001-AC-2\n",
        "void check_fan(int unused) { }\n",
        "#endif\n",
        "int main(void) {\n",
        "  UNITY_BEGIN();\n",
        "  RUN_TEST(check_far);\n",
        "  RUN_TEST(check_led);\n",
        "  RUN_TEST(check_fan);\n",
        "  RUN_TEST(check_far, 17);\n",
        "  return UNITY_END();\n",
        "}\n",
    );
    let extracted = extract_file("tests/led.c", SourceLanguage::C, source);
    let tests = extracted
        .symbols
        .iter()
        .map(|symbol| (symbol.qualified_name.as_str(), symbol.line, symbol.kind))
        .collect::<Vec<_>>();
    assert_eq!(
        tests,
        [
            ("check_led", 4, SymbolKind::TestFunction),
            ("check_fan", 7, SymbolKind::Function),
            ("check_fan", 10, SymbolKind::Function),
            ("main", 12, SymbolKind::Function),
        ]
    );
    let reports = extracted
        .diagnostics
        .iter()
        .filter(|diagnostic| !diagnostic.reason.starts_with("symbol-id-collision"))
        .map(|diagnostic| {
            assert_eq!(
                diagnostic.severity,
                quire_rs::symbols::DiagnosticSeverity::Warning
            );
            diagnostic.reason.as_str()
        })
        .collect::<Vec<_>>();
    let far =
        "RUN_TEST(check_far) makes nothing a test here: this file does not define this function";
    assert_eq!(
        reports,
        [
            format!("unbound-registration: tests/led.c:14 {far}"),
            "unbound-registration: tests/led.c:16 RUN_TEST(check_fan) makes nothing a test here: \
             this file defines this function more than once"
                .to_owned(),
            format!("unbound-registration: tests/led.c:17 {far}"),
        ]
    );
    let graph = quire_rs::symbols::trace::bind(&extracted, &comment_model(&coverage_registry()));
    let bound = graph
        .verifies
        .iter()
        .map(|relation| (relation.trace_id.as_str(), relation.symbol.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(bound, [("FR-001-AC-1", "check_led")]);
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-60")]
#[test]
fn a_c_container_is_a_definition_and_no_mention() {
    let source = concat!(
        "// implements: FR-001-AC-1\n",
        "struct lamp;\n",
        "enum colour paint(struct lamp *p, union cell *q) {\n",
        "  struct lamp *r = p;\n",
        "  return sizeof(struct lamp);\n",
        "}\n",
        "struct lamp { struct lamp *next; enum colour { red } c; };\n",
        "union cell { int a; };\n",
    );
    assert_eq!(
        names_and_lines("src/lamp.c", source),
        expected(&[("paint", 3), ("lamp", 7), ("lamp.colour", 7), ("cell", 8)])
    );
    assert_eq!(claims("src/lamp.c", source), expected_claims(&[]));
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-60")]
#[test]
fn a_cpp_container_is_a_definition_and_no_mention() {
    assert_eq!(
        names_and_lines(
            "src/lamp.cpp",
            concat!(
                "class Lamp;\n",
                "enum class Mode : int;\n",
                "int use(struct Lamp *p, class Fan &q) { return sizeof(struct Lamp); }\n",
                "class Lamp final { friend class Fan; Lamp() = default; };\n",
                "union Cell { int a; int get() { return a; } };\n",
                "enum class Mode : int { off };\n",
            )
        ),
        expected(&[
            ("use", 3),
            ("Lamp", 4),
            ("Lamp.Lamp", 4),
            ("Cell", 5),
            ("Cell.get", 5),
            ("Mode", 6),
        ])
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-61")]
#[test]
fn a_comment_above_an_enclosing_c_declaration_binds_the_struct() {
    let source = concat!(
        "// implements: FR-001-AC-1\n",
        "typedef struct lamp { int a; } lamp_t;\n",
        "// implements: FR-001-AC-2\n",
        "static struct fan { int a; } the_fan;\n",
        "// implements: FR-001-AC-3\n",
        "struct bulb { int a; };\n",
        "// implements: FR-001-AC-4\n",
        "\n",
        "typedef struct far { int a; } far_t;\n",
        "// implements: FR-001-AC-5\n",
        "int count(struct inner { int a; } *p) { return sizeof(struct cast { int b; }); }\n",
    );
    assert_eq!(
        claims("src/lamp.c", source),
        expected_claims(&[
            ("FR-001-AC-1", "lamp"),
            ("FR-001-AC-2", "fan"),
            ("FR-001-AC-3", "bulb"),
            ("FR-001-AC-5", "count"),
        ])
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-61")]
#[test]
fn a_comment_above_an_enclosing_cpp_declaration_binds_the_definition() {
    let source = concat!(
        "// implements: FR-001-AC-1\n",
        "template <class T> class Shelf { T a; };\n",
        "// implements: FR-001-AC-2\n",
        "template <class T>\n",
        "T *pick(T *a) { return a; }\n",
        "// implements: FR-001-AC-3\n",
        "extern \"C\" int linked(int a) { return a; }\n",
        "// implements: FR-001-AC-4\n",
        "int plain(int a) { return a; }\n",
        "class X {\n",
        "  // implements: FR-001-AC-5\n",
        "  template <class T> T *member(T *a) { return a; }\n",
        "  // implements: FR-001-AC-6\n",
        "  friend int pal(int a) { return a; }\n",
        "  // implements: FR-001-AC-7\n",
        "  struct In { int q; } in;\n",
        "};\n",
        "// implements: FR-001-AC-8\n",
        "extern \"C\" {\n",
        "int listed(int a) { return a; }\n",
        "}\n",
        "template <class T>\n",
        "// implements: FR-001-AC-9\n",
        "T *close(T *a) { return a; }\n",
    );
    assert_eq!(
        claims("src/shelf.cpp", source),
        expected_claims(&[
            ("FR-001-AC-1", "Shelf"),
            ("FR-001-AC-2", "pick"),
            ("FR-001-AC-3", "linked"),
            ("FR-001-AC-4", "plain"),
            ("FR-001-AC-5", "X.member"),
            ("FR-001-AC-6", "X.pal"),
            ("FR-001-AC-7", "X.In"),
            ("FR-001-AC-9", "close"),
        ])
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-62", "FR-051-AC-69")]
#[test]
fn a_framework_test_that_does_not_count_says_why() {
    const PATH: &str = "tests/suite.cpp";
    let report = |source: &str| {
        let extracted = extract_file(PATH, SourceLanguage::Cpp, source);
        assert!(extracted.symbols.is_empty(), "{:#?}", extracted.symbols);
        assert_eq!(extracted.diagnostics.len(), 1, "{source}");
        extracted.diagnostics[0].reason.clone()
    };
    let missing = "counts as no test here: this file must itself include gtest/gtest.h";
    for (source, start, cause) in [
        (
            "#include <gmock/gmock.h>\n// trace: FR-001-AC-7\nTEST(Suite, Case) { }\n",
            "uncounted-test: tests/suite.cpp:3 TEST ",
            missing,
        ),
        (
            "TEST_F(Suite, Case) { }\n",
            "uncounted-test: tests/suite.cpp:1 TEST_F ",
            missing,
        ),
        (
            "#include <gtest/gtest.h>\n#include <CppUTest/TestHarness.h>\nTEST(Suite, Case) { }\n",
            "uncounted-test: tests/suite.cpp:3 TEST ",
            "and not both",
        ),
        (
            "#include <gtest/gtest.h>\n#undef TEST\nTEST(Suite, Case) { }\n",
            "uncounted-test: tests/suite.cpp:3 TEST ",
            "this file defines or undefines the macro itself on line 2",
        ),
        (
            "#include <gtest/gtest.h>\n\n#define TEST(a, b) void a##b()\nTEST(Suite, Case) { }\n",
            "uncounted-test: tests/suite.cpp:4 TEST ",
            "this file defines or undefines the macro itself on line 3",
        ),
        (
            "#include <gtest/gtest.h>\n#ifdef SLOW\nTEST(Suite, Case) { }\n#endif\n",
            "uncounted-test: tests/suite.cpp:3 TEST ",
            "outside any conditional",
        ),
        (
            "#include <gtest/gtest.h>\nvoid TEST(Suite, Case) { }\n",
            "uncounted-test: tests/suite.cpp:2 TEST ",
            "no type or macro before it",
        ),
        (
            "#include <gtest/gtest.h>\nint *TEST(Suite, Case) { }\n",
            "uncounted-test: tests/suite.cpp:2 TEST ",
            "no type or macro before it",
        ),
        (
            "#if 0\n#include <gtest/gtest.h>\n#endif\nTEST(Suite, Case) { }\n",
            "uncounted-test: tests/suite.cpp:4 TEST ",
            missing,
        ),
        (
            "#include <gtest/gtest.h>\n#if 1\nTEST(Suite, Case) { }\n#else\nTEST(Suite, Off) { }\n#endif\n",
            "uncounted-test: tests/suite.cpp:3 TEST ",
            "outside any conditional",
        ),
        (
            "#include <gtest/gtest.h>\nBEGIN_OLD_API\nTEST(Suite, Case) { }\n",
            "uncounted-test: tests/suite.cpp:2 TEST ",
            "no type or macro before it",
        ),
    ] {
        let reason = report(source);
        assert!(reason.starts_with(start), "{reason}");
        assert!(reason.contains(cause), "{reason}");
    }
    assert_eq!(
        names_and_lines(PATH, "#include <gtest/gtest.h>\nTEST(Suite, Case) { }\n"),
        expected(&[("Suite.Case", 2)])
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-9")]
#[test]
fn a_brace_split_inside_a_c_body_leaves_the_file_readable() {
    let body = "int f(int a) { if (a) {\n#ifdef X\n }\n#endif\n return 0; }\n";
    let after = "char *g(int a) { return 0; }\n";
    assert_eq!(
        names_and_lines("src/split.c", &format!("{body}{after}")),
        expected(&[("f", 1), ("g", 6)])
    );
    let around = format!("#ifdef X\nstruct room {{\n#endif\n{after}#ifdef X\n}};\n#endif\n");
    let extracted = extract_file("src/around.c", SourceLanguage::C, &around);
    assert!(extracted.symbols.is_empty(), "{:#?}", extracted.symbols);
    assert_eq!(extracted.diagnostics.len(), 1);
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-61", "FR-051-AC-67")]
#[test]
fn nothing_in_a_c_body_is_listed_and_a_definition_there_is_reported() {
    // Each block stands alone in a body, below a comment with a claim.
    for (block, reports) in [
        ("LOG_BLOCK(*check_led()) { go(); }", &[][..]),
        ("WITH_LOCK(*lock_of(a)) { go(); }", &[]),
        ("LOG(name) { go(); }", &[]),
        ("Q_GUARD LOOP { go(); }", &[]),
        ("LOG(name)(a) { go(); }", &["definition-in-body:4"]),
        ("if (a) { go(); } else LOOP(b) { go(); }", &[]),
        (
            "Q_GUARD\n foreach(x, xs) { go(); }",
            &["definition-in-body:4"],
        ),
        ("UNUSED(a)\n if (a) { go(); }", &["definition-in-body:4"]),
        ("int nested(int b) { return b; }", &["definition-in-body:4"]),
        (
            "row_t *nested(int b) { return b; }",
            &["definition-in-body:4"],
        ),
        (
            "row_t (*nested(int b))(int) { return b; }",
            &["definition-in-body:4"],
        ),
    ] {
        let source = format!(
            "// implements: FR-001-AC-1\nvoid host(int a) {{\n  \
             // implements: FR-001-AC-2\n  {block}\n}}\n"
        );
        assert_read("src/host.c", &source, &[("host", 2)], reports);
        assert_eq!(
            claims("src/host.c", &source),
            expected_claims(&[("FR-001-AC-1", "host")]),
            "{block}"
        );
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-61", "FR-051-AC-67")]
#[test]
fn nothing_in_a_cpp_body_is_listed_and_a_definition_there_is_reported() {
    for (block, reports) in [
        ("LOG_BLOCK(*check_led()) { go(); }", &[][..]),
        ("WITH_LOCK(*lock_of(a)) { go(); }", &[]),
        ("UNUSED(a)\n if (a) { go(); }", &[]),
        ("auto run = [](int b) { LOG(b) { go(); } };", &[]),
        (
            "Q_GUARD\n foreach(x, xs) { go(); }",
            &["definition-in-body:4"],
        ),
        ("int nested(int b) { return b; }", &["definition-in-body:4"]),
        ("Lamp::Lamp(int b) { }", &["definition-in-body:4"]),
        ("Lamp::operator int() const { }", &["definition-in-body:4"]),
        ("operator int() { }", &["definition-in-body:4"]),
        ("~Lamp() { }", &["definition-in-body:4"]),
        (
            "void TEST_GROUP(int b) { int nested(int c) { return c; } }",
            &["definition-in-body:4", "definition-in-body:4"],
        ),
        (
            "auto run = [](int b) { int nested(int c) { return c; } };",
            &["definition-in-body:4"],
        ),
    ] {
        let source = format!(
            "// implements: FR-001-AC-1\nvoid host(int a) {{\n  \
             // implements: FR-001-AC-2\n  {block}\n}}\n"
        );
        assert_read("src/host.cpp", &source, &[("host", 2)], reports);
        assert_eq!(
            claims("src/host.cpp", &source),
            expected_claims(&[("FR-001-AC-1", "host")]),
            "{block}"
        );
    }
    // A local class defines its methods, in a function and in a lambda.
    assert_read(
        "src/host.cpp",
        concat!(
            "void host() {\n",
            "  struct Local { int level() { LOG(x) { } return 1; } };\n",
            "  auto run = [] { struct Inner { int level() { return 1; } }; };\n",
            "}\n",
        ),
        &[
            ("host", 1),
            ("Local", 2),
            ("Local.level", 2),
            ("Inner", 3),
            ("Inner.level", 3),
        ],
        &[],
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-62", "FR-051-AC-67")]
#[test]
fn a_definition_that_a_misread_brace_moves_into_a_body_is_reported() {
    // The macros hold a brace each, so `check` seems to stand in `host`.
    let host = "void host(int x) {\n  WHEN(x) {\n  go();\n  END_WHEN\n}\n";
    let source = format!("{host}void check(void) {{ }}\n}}\nint after(int a) {{ return a; }}\n");
    assert_read(
        "src/host.c",
        &source,
        &[("host", 1), ("after", 8)],
        &["definition-in-body:6"],
    );
    // A registration of such a definition resolves to nothing.
    let source = format!(
        "#include \"unity.h\"\n{source}\
         int main(void) {{ UNITY_BEGIN(); RUN_TEST(check); return UNITY_END(); }}\n"
    );
    let extracted = extract_file("tests/host.c", SourceLanguage::C, &source);
    assert!(extracted
        .symbols
        .iter()
        .all(|symbol| symbol.kind == SymbolKind::Function && symbol.qualified_name != "check"));
    assert_eq!(extracted.diagnostics.len(), 2);
    assert!(extracted.diagnostics[0]
        .reason
        .starts_with("unbound-registration: tests/host.c:10 RUN_TEST(check) "));
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-67")]
#[test]
fn an_enum_behind_a_macro_is_reported_and_an_enum_variable_is_not() {
    assert_read(
        "src/colour.hpp",
        concat!(
            "enum class EXPORT COLOUR { red, green };\n",
            "enum struct EXPORT ONE { red };\n",
            "enum EXPORT TWO { a = 1, b };\n",
            "struct Lamp { enum class EXPORT IN { on, off }; enum EXPORT OUT { up, down }; };\n",
            "enum colour one{red};\n",
            "enum colour one_noted{red /* the default */};\n",
            "enum colour list[]{red, green};\n",
            "enum colour set = {red};\n",
            "struct point here{1, 2};\n",
            "enum class Mode { on, off } mode;\n",
            "struct Fan { enum colour one{red}; int two[2]{1, 2}; };\n",
        ),
        &[("Lamp", 4), ("Mode", 10), ("Fan", 11)],
        &[
            "unnamed-declaration:1",
            "unnamed-declaration:2",
            "unnamed-declaration:3",
            "unnamed-declaration:4",
            "unnamed-declaration:4",
        ],
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-61")]
#[test]
fn a_comment_above_a_linkage_block_binds_nothing() {
    let source = concat!(
        "// implements: FR-001-AC-1\n",
        "extern \"C\" {\n",
        "// implements: FR-001-AC-2\n",
        "int level(void) { return 1; }\n",
        "}\n",
    );
    assert_eq!(
        claims("src/lamp.cpp", source),
        expected_claims(&[("FR-001-AC-2", "level")])
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-70")]
#[test]
fn a_c_branch_that_a_literal_condition_disables_gives_nothing() {
    let source = concat!(
        "#if 0 // off\n",
        "// implements: FR-001-AC-1\nint a(void) { }\n",
        "#elif X\nint b(void) { }\n",
        "#else\n",
        "// implements: FR-001-AC-2\nint c(void) { }\n",
        "#endif\n",
        "#if 1 /* on */\n",
        "// implements: FR-001-AC-3\nint d(void) { }\n",
        "#elif X\nint e(void) { }\n",
        "#else\n",
        "// implements: FR-001-AC-4\nint f(void) { }\nFN(odd)(int x) { }\n",
        "#endif\n",
        "#if (0)\nint g(void) { }\n#endif\n",
        "#if FEATURE\nint h(void) { }\n#else\nint i(void) { }\n#endif\n",
        "void body(void) {\n#if 0\n  struct off { int a; };\n#else\n  struct on { int a; };\n#endif\n}\n",
    );
    assert_read(
        "src/branch.c",
        source,
        &[
            ("b", 5),
            ("c", 8),
            ("d", 12),
            ("g", 21),
            ("h", 24),
            ("i", 26),
            ("body", 28),
            ("on", 32),
        ],
        &[],
    );
    assert_eq!(
        claims("src/branch.c", source),
        expected_claims(&[("FR-001-AC-2", "c"), ("FR-001-AC-3", "d")])
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-62", "FR-051-AC-70")]
#[test]
fn a_unity_registration_reads_no_disabled_branch() {
    const MAIN: &str = "int main(void) { UNITY_BEGIN(); RUN_TEST(check); return UNITY_END(); }\n";
    let read = |source: String| extract_file("tests/check.c", SourceLanguage::C, &source);
    let absent = read(format!(
        "#include \"unity.h\"\nvoid check(void);\n#if 0\nvoid check(void) {{ }}\n#endif\n{MAIN}"
    ));
    assert_eq!(absent.symbols.len(), 1, "{:#?}", absent.symbols);
    assert_eq!(absent.symbols[0].qualified_name, "main");
    assert_eq!(absent.diagnostics.len(), 1);
    assert!(absent.diagnostics[0]
        .reason
        .starts_with("unbound-registration: tests/check.c:6 RUN_TEST(check) "));
    for (source, kind, line) in [
        (
            format!("#include \"unity.h\"\n#if 0\nvoid check(void) {{ }}\n#else\nvoid check(void) {{ }}\n#endif\n{MAIN}"),
            SymbolKind::TestFunction,
            5,
        ),
        (
            format!("#if 0\n#include \"unity.h\"\n#endif\nvoid check(void) {{ }}\n{MAIN}"),
            SymbolKind::Function,
            4,
        ),
    ] {
        let extracted = read(source);
        assert!(extracted.diagnostics.is_empty(), "{:#?}", extracted.diagnostics);
        let check = extracted
            .symbols
            .iter()
            .filter(|symbol| symbol.qualified_name == "check")
            .map(|symbol| (symbol.kind, symbol.line))
            .collect::<Vec<_>>();
        assert_eq!(check, [(kind, line)]);
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-70")]
#[test]
fn a_cpp_branch_that_a_literal_condition_disables_gives_nothing() {
    let source = concat!(
        "#include <gtest/gtest.h>\n",
        "#if 0\n#define TEST(a, b) fake(a, b)\nTEST(Suite, Off) { }\n#endif\n",
        "TEST(Suite, On) { }\n",
        "class Lamp {\n",
        "#if 0\n  // implements: FR-001-AC-1\n  void off() { }\n",
        "#else\n  // implements: FR-001-AC-2\n  void on() { }\n#endif\n",
        "};\n",
        "#if 0\nenum class EXPORT Colour { red, green };\n#endif\n",
    );
    assert_read(
        "tests/branch.cpp",
        source,
        &[("Suite.On", 6), ("Lamp", 7), ("Lamp.on", 13)],
        &[],
    );
    assert_eq!(
        claims("tests/branch.cpp", source),
        expected_claims(&[("FR-001-AC-2", "Lamp.on")])
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-61", "FR-051-AC-62", "FR-051-AC-67")]
#[test]
fn a_c_macro_call_that_reads_like_a_definition_is_reported() {
    for definition in [
        "DEFINE(*check)(int x) { go(); }",
        "int (*check)(int x) { go(); }",
        "row_t (*check[2])(int x) { go(); }",
        "GUARD check(x, xs) { go(); }",
        "UNUSED(a) check(x, xs) { go(); }",
        "GUARD if (x) { go(); }",
    ] {
        let source = format!("// implements: FR-001-AC-1\n{definition}\nint live(void) {{ }}\n");
        assert_read(
            "src/guard.c",
            &source,
            &[("live", 3)],
            &["unnamed-declaration:2"],
        );
        assert!(claims("src/guard.c", &source).is_empty(), "{definition}");
    }
    let registered = extract_file(
        "tests/guard.c",
        SourceLanguage::C,
        concat!(
            "#include \"unity.h\"\nvoid check(void);\nDEFINE(*check)(int x) { go(); }\n",
            "int main(void) { UNITY_BEGIN(); RUN_TEST(check); return UNITY_END(); }\n",
        ),
    );
    assert_eq!(registered.symbols.len(), 1, "{:#?}", registered.symbols);
    assert_eq!(registered.symbols[0].qualified_name, "main");
    assert_eq!(registered.diagnostics.len(), 2);
    assert!(registered.diagnostics[0]
        .reason
        .starts_with("unbound-registration: tests/guard.c:4 RUN_TEST(check) "));
    // These are definitions, or read the same as one.
    assert_eq!(
        names_and_lines(
            "src/plain.c",
            concat!(
                "row_t (*pick(int x))(int y) { }\n",
                "row_t old(a, b) int a, b; { }\n",
                "BOOL get(VOID) { }\n",
                "row_t put(row_t a, row_t b) { }\n",
                "int bare(a, b) { }\n",
                "DEFINE(*made())(int x) { }\n",
            )
        ),
        expected(&[
            ("pick", 1),
            ("old", 2),
            ("get", 3),
            ("put", 4),
            ("bare", 5),
            ("made", 6)
        ])
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-66", "FR-051-AC-67")]
#[test]
fn a_cpp_pointer_with_a_body_is_reported_and_no_function() {
    assert_read(
        "src/guard.cpp",
        concat!(
            "DEFINE(*check)(int x) { go(); }\n",
            "row_t (&check)(int x) { go(); }\n",
            "row_t (Lamp::*check)(int x) { go(); }\n",
            "int (Lamp::plain)(int x) { go(); }\n",
            "row_t (room::Lamp::*pick(int x))(int y) { go(); }\n",
            "Status on(Event, Context) { }\n",
        ),
        &[("Lamp.plain", 4), ("pick", 5), ("on", 6)],
        &[
            "unnamed-declaration:1",
            "unnamed-declaration:2",
            "unnamed-declaration:3",
        ],
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-64", "FR-062-AC-1")]
#[test]
fn a_pure_virtual_member_is_a_declaration_and_takes_no_claim() {
    let source = concat!(
        "struct Lamp {\n",
        "  // implements: FR-001-AC-1\n  virtual ~Lamp() = 0;\n",
        "  // implements: FR-001-AC-2\n  virtual void on() = 0;\n",
        "  // implements: FR-001-AC-3\n  virtual Lamp &operator=(int) = 0;\n",
        "  // implements: FR-001-AC-4\n  virtual operator int() const = 0;\n",
        "  // implements: FR-001-AC-5\n  Lamp() = default;\n",
        "};\n",
        "// implements: FR-001-AC-6\nLamp::~Lamp() { }\n",
    );
    assert_read(
        "src/lamp.cpp",
        source,
        &[("Lamp", 1), ("Lamp.Lamp", 11), ("Lamp.~Lamp", 14)],
        &[],
    );
    assert_eq!(
        claims("src/lamp.cpp", source),
        expected_claims(&[("FR-001-AC-5", "Lamp.Lamp"), ("FR-001-AC-6", "Lamp.~Lamp")])
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-60")]
#[test]
fn the_type_of_a_new_expression_or_a_lambda_result_is_no_container() {
    assert_read(
        "src/make.cpp",
        concat!(
            "void make() {\n",
            "  auto run = []() -> struct lamp { return {}; };\n",
            "  use(new struct lamp{});\n",
            "  use(new struct lamp{1});\n",
            "  struct local { int a; };\n",
            "}\n",
        ),
        &[("make", 1), ("local", 5)],
        &[],
    );
}

#[trace("FR-051-AC-63")]
#[test]
fn make_ci_runs_the_suite_with_both_c_family_features() {
    let makefile = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Makefile"))
        .expect("the Makefile");
    assert!(makefile
        .lines()
        .any(|line| line.starts_with("ci:") && line.contains(" test-c-family ")));
    assert!(makefile
        .contains("test-c-family:\n\t$(CARGO) test --locked --features c-symbols,cpp-symbols\n"));
}

/// A C++ header with an export macro, and one with the macros of Qt.
#[cfg(feature = "cpp-symbols")]
const EXPORTED_LAMP: &str = concat!(
    "#pragma once\n",
    "// implements: FR-001-AC-1\n",
    "class LAMP_API Lamp : public Device {\n",
    "public:\n",
    "  LAMP_API Lamp();\n",
    "  // implements: FR-001-AC-2\n",
    "  int level() const { return 1; }\n",
    "};\n",
    "// implements: FR-001-AC-3\n",
    "LAMP_API int rooms(int floor) { return floor; }\n",
);
#[cfg(feature = "cpp-symbols")]
const QT_LAMP: &str = concat!(
    "class Lamp : public QObject\n{\n",
    "    Q_OBJECT\n",
    "    Q_PROPERTY(int level READ level NOTIFY levelChanged)\n\n",
    "public:\n",
    "    explicit Lamp(QObject *parent = nullptr);\n",
    "    // implements: FR-001-AC-1\n",
    "    int level() const { return 1; }\n\n",
    "signals:\n",
    "    void levelChanged(int level);\n\n",
    "public slots:\n",
    "    void setLevel(int level) { }\n\n",
    "private:\n",
    "    Q_DISABLE_COPY(Lamp)\n",
    "    int m_level;\n",
    "};\n",
);

/// The paths under which a build reads C++ header text as C++.
#[cfg(feature = "cpp-symbols")]
fn cpp_header_paths() -> Vec<&'static str> {
    let mut paths = vec!["include/lamp.hpp"];
    if cfg!(feature = "c-symbols") {
        paths.push("include/lamp.h");
    }
    paths
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-73", "FR-051-AC-74")]
#[test]
fn a_cpp_header_with_an_export_macro_or_q_object_gives_its_class_and_methods() {
    for path in cpp_header_paths() {
        assert_read(
            path,
            EXPORTED_LAMP,
            &[("Lamp", 3), ("Lamp.level", 7), ("rooms", 10)],
            &[],
        );
        assert_eq!(
            claims(path, EXPORTED_LAMP),
            expected_claims(&[
                ("FR-001-AC-1", "Lamp"),
                ("FR-001-AC-2", "Lamp.level"),
                ("FR-001-AC-3", "rooms"),
            ]),
            "{path}"
        );

        assert_read(
            path,
            QT_LAMP,
            &[("Lamp", 1), ("Lamp.level", 9), ("Lamp.setLevel", 15)],
            &[],
        );
        assert_eq!(
            claims(path, QT_LAMP),
            expected_claims(&[("FR-001-AC-1", "Lamp.level")]),
            "{path}"
        );
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-73")]
#[test]
fn a_macro_in_a_cpp_class_head_is_not_the_name_of_the_class() {
    for (head, name) in [
        ("class LAMP_API Lamp : public Device", "Lamp"),
        ("class LAMP_API Lamp", "Lamp"),
        ("class LAMP_API Lamp final : public Device", "Lamp"),
        ("class LAMP_API Lamp FINAL : public Device", "Lamp"),
        ("class Lamp FINAL : public Device", "Lamp"),
        (
            "class LAMP_API LAMP_OLD(\"use Fan\") Lamp : public Device",
            "Lamp",
        ),
        ("class API(1) Lamp", "Lamp"),
        ("class API(1) lamp", "lamp"),
        ("struct lamp ALIGNED(8)", "lamp"),
        (
            "class __declspec(dllexport) LAMP_API Lamp : public Device",
            "Lamp",
        ),
        ("class [[nodiscard]] LAMP_API Lamp : public Device", "Lamp"),
        ("class LAMP_API Lamp<int> : public Device", "Lamp"),
        ("class LAMP_API room::Lamp : public Device", "room.Lamp"),
        (
            "class LAMP_API Lamp : public room::Device<int>, private Fan",
            "Lamp",
        ),
    ] {
        assert_read(
            "src/lamp.hpp",
            &format!("{head} {{\n  int level() const {{ return 1; }}\n}};\nint after() {{ return 1; }}\n"),
            &[(name, 1), (&format!("{name}.level"), 2), ("after", 4)],
            &[],
        );
    }
    // Only the constructor or destructor tells the two names apart.
    for body in ["public: LED(); ", "public: ~LED(); "] {
        for head in ["class LAMP_API LED", "class LED LAMP_API"] {
            let source = format!("{head} : public Device {{ {body}int on; }};\n");
            assert_read("src/lamp.hpp", &source, &[("LED", 1)], &[]);
        }
    }
    assert_read(
        "src/lamp.hpp",
        "class lamp_api Lamp { Lamp(); int on; };\n",
        &[("Lamp", 1)],
        &[],
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-67", "FR-051-AC-73")]
#[test]
fn a_cpp_class_head_with_no_certain_name_lists_no_class() {
    for source in [
        "class LAMP_API LED { int on; };\nint after() { return 1; }\n",
        "class lamp_api Lamp { int on; };\nint after() { return 1; }\n",
    ] {
        assert_read(
            "src/lamp.hpp",
            source,
            &[("after", 2)],
            &["unnamed-declaration:1"],
        );
    }
    // Text with the same shape that defines no class.
    for source in [
        "struct point origin{1, 2};\n",
        "struct POINT origin{1, 2};\n",
        "struct POINT origin{make(1), {2}};\n",
        "struct POINT origin{[] { return 1; }()};\n",
        "struct LAMP_API Lamp { };\n",
        "class LAMP_API Lamp;\n",
        "class LAMP_API Lamp *lamp;\n",
        "enum COLOUR one{red};\n",
    ] {
        let source = format!("{source}LAMP_API int after() {{ return 1; }}\n");
        assert_read("src/lamp.hpp", &source, &[("after", 2)], &[]);
    }
    // Where nothing can be replaced, or the macro stands in a parameter list,
    // the file stays unreadable.
    for unread in [
        "class LAMP_API LED : public Device { int on; };\n",
        "class first_api second_api Lamp { int on; };\n",
        "friend_t f(struct LAMP_API Lamp *lamp);\n",
    ] {
        let read = extract_file("src/lamp.hpp", SourceLanguage::Cpp, unread);
        assert!(read.symbols.is_empty(), "{unread}");
        assert!(
            read.diagnostics[0].reason.starts_with("line 1: "),
            "{unread}"
        );
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-73")]
#[test]
fn an_enum_behind_a_macro_is_listed() {
    for head in [
        "enum class LAMP_API Colour",
        "enum LAMP_API Colour",
        "enum LAMP_API Colour : int",
        "enum struct API(1) Colour : unsigned char",
    ] {
        assert_read(
            "src/lamp.hpp",
            &format!("{head} {{ red, green }};\n"),
            &[("Colour", 1)],
            &[],
        );
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-73")]
#[test]
fn a_macro_alone_in_a_class_body_hides_no_member() {
    for (member, line) in [
        ("Q_OBJECT\n  int on;\n", 4),
        ("Q_OBJECT\n\npublic:\n", 5),
        ("Q_OBJECT\n  QString text;\n", 4),
        (
            "Q_OBJECT\n  Q_CLASSINFO(\"a\", \"b\")\n  QString text;\n",
            5,
        ),
        ("Q_OBJECT\n  friend class Fan;\n", 4),
        ("Q_OBJECT\n  using Base::Base;\n", 4),
        ("Q_OBJECT\n#ifdef WITH_FAN\n  int fan;\n#endif\n", 6),
        (
            "Q_PROPERTY(int level READ level)\n  Q_ENUM(Colour)\n  static int count;\n",
            5,
        ),
        ("Q_PROPERTY(int level READ level)\n  virtual ~Lamp();\n", 4),
        ("signals:\n  QVector<int> changed();\n", 4),
        ("Q_SIGNALS:\n  void changed();\n", 4),
        ("private Q_SLOTS:\n  void change();\n", 4),
        ("uint32_t mode : 3;\n  Q_OBJECT\nprotected:\n", 5),
    ] {
        assert_read(
            "src/lamp.hpp",
            &format!("class Lamp {{\n  {member}  int level() {{ return 1; }}\n}};\n"),
            &[("Lamp", 1), ("Lamp.level", line)],
            &[],
        );
    }
    // A macro at the end of the class, and in a class behind a macro.
    assert_read(
        "src/lamp.hpp",
        "struct LAMP_API Lamp { int f() { return 1; }\n  Q_GADGET\n};\nstruct Fan { int g() { return 1; }\n  Q_ENUM(Mode) };\n",
        &[("Lamp", 1), ("Lamp.f", 1), ("Fan", 4), ("Fan.g", 4)],
        &[],
    );
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-73")]
#[test]
fn a_macro_among_the_specifiers_is_not_the_name_of_the_function() {
    let mut paths = header_paths();
    if cfg!(feature = "c-symbols") {
        paths.push("src/lamp.c");
    }
    for path in paths {
        assert_read(
            path,
            concat!(
                "LAMP_API void first(int a) { }\n",
                "void LAMP_API second(int a) { }\n",
                "static LAMP_INLINE lamp_t *third(int a) { return 0; }\n",
                "LAMP_API lamp_t fourth(int a) { return a; }\n",
                "lamp_t LAMP_API fifth(int a) { return a; }\n",
                "API(1) int sixth(int a) { return a; }\n",
                "const char * LAMP_API seventh(int a) { return 0; }\n",
                "extern LAMP_API const struct lamp shared;\n",
                "LAMP_API struct lamp *eighth(int a) { return 0; }\n",
                "LAMP_API LAMP_INLINE unsigned long ninth(int a) { return a; }\n",
                "LAMP_BEGIN\n\ntypedef enum { off, on } lamp_state;\n",
                "LAMP_API\nint tenth(int a) { return a; }\n",
                "Foo bar baz(int a) { return a; }\n",
                "LAMP_API int cold(int a) __attribute__((cold));\n",
                "static struct lamp make(int a) { struct lamp one; return one; }\n",
            ),
            &[
                ("first", 1),
                ("second", 2),
                ("third", 3),
                ("fourth", 4),
                ("fifth", 5),
                ("sixth", 6),
                ("seventh", 7),
                ("eighth", 9),
                ("ninth", 10),
                ("lamp_state", 13),
                ("tenth", 15),
                ("baz", 16),
                ("make", 18),
            ],
            &[],
        );
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-73")]
#[test]
fn a_macro_among_the_specifiers_of_a_member_is_not_its_name() {
    assert_read(
        "src/lamp.hpp",
        concat!(
            "class Lamp {\n",
            "  LAMP_INLINE bool on() const { return true; }\n",
            "  LAMP_INLINE explicit Lamp(int a) { }\n",
            "  LAMP_INLINE ~Lamp() { }\n",
            "  LAMP_OLD(\"use on\") bool lit() const { return true; }\n",
            "  LAMP_INLINE std::vector<int> all() { return {}; }\n",
            "  static LAMP_INLINE constexpr Lamp *of(int a) { return 0; }\n",
            "  LAMP_INLINE bool operator==(const Lamp &o) const { return true; }\n",
            "  LAMP_INLINE operator bool() const { return true; }\n",
            "};\n",
        ),
        &[
            ("Lamp", 1),
            ("Lamp.on", 2),
            ("Lamp.Lamp", 3),
            ("Lamp.~Lamp", 4),
            ("Lamp.lit", 5),
            ("Lamp.all", 6),
            ("Lamp.of", 7),
            ("Lamp.operator==", 8),
            ("Lamp.operator bool", 9),
        ],
        &[],
    );
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-73")]
#[test]
fn macros_with_arguments_after_another_macro_on_a_line_are_read() {
    let mut paths = header_paths();
    if cfg!(feature = "c-symbols") {
        paths.push("src/lamp.c");
    }
    for path in paths {
        assert_read(
            path,
            concat!(
                "LAMP_API LAMP_DEPRECATED(\"use g\") int f(int a) { return a; }\n",
                "API(1) OLD(2) int g(int a) { return a; }\n",
            ),
            &[("f", 1), ("g", 2)],
            &[],
        );
    }
    if cfg!(feature = "cpp-symbols") {
        assert_read(
            "src/lamp.hpp",
            concat!(
                "class Lamp {\n",
                "  LAMP_API LAMP_DEPRECATED(\"use g\") Lamp(int a) { }\n",
                "  LAMP_API LAMP_DEPRECATED(\"use g\") int f(int a) { return a; }\n",
                "};\n",
            ),
            &[("Lamp", 1), ("Lamp.Lamp", 2), ("Lamp.f", 3)],
            &[],
        );
    }
}

/// The second reading of this file does not parse, so the first one stands.
#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-74")]
#[test]
fn a_second_reading_that_does_not_parse_is_not_taken() {
    assert_read(
        "src/lamp.hpp",
        concat!(
            "struct EXPORT LAMP { int a; };\n",
            "struct lamp MAKE(int a) { switch (a) { default: return a; } }\n",
        ),
        &[("MAKE", 2)],
        &["unnamed-declaration:1"],
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-73")]
#[test]
fn a_c_struct_behind_a_macro_is_listed_and_other_shapes_are_not() {
    assert_read(
        "src/lamp.c",
        concat!(
            "struct __packed lamp { int on; };\n",
            "struct fan __packed { int on; };\n",
            "union ALIGNED(8) shade { int on; };\n",
            "typedef struct LAMP_API cable { int on; } cable_t;\n",
            "struct __packed lamp *light(int a) { return 0; }\n",
            "struct LAMP_API LED { int on; };\n",
        ),
        &[
            ("lamp", 1),
            ("fan", 2),
            ("shade", 3),
            ("cable", 4),
            ("light", 5),
        ],
        &["unnamed-declaration:6"],
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-73")]
#[test]
fn a_name_that_can_be_a_function_is_replaced_by_nothing() {
    // None of these may be listed under another name than its own.
    for (source, own) in [
        (
            "main(argc, argv) int argc; char **argv; { return 0; }\n",
            "main",
        ),
        ("pick(cb) int cb(); { return 0; }\n", "pick"),
        (
            "int print(const char *f, ...) FORMAT(1, 2) { return 0; }\n",
            "print",
        ),
        (
            "int LAMP_API print(const char *f, ...) FORMAT(1, 2) { return 0; }\n",
            "print",
        ),
        (
            "lamp_t print(const char *f) FORMAT(1, 2) { return 0; }\n",
            "print",
        ),
        ("int print P((int a)) { return 0; }\n", "print"),
        ("char *print P((int a)) { return 0; }\n", "print"),
        ("int print ARGS(a) { return 0; }\n", "print"),
        ("struct lamp make(int a) { int on; return a; }\n", "make"),
        ("struct lamp MAKE(int a) { int on; return a; }\n", "MAKE"),
        ("DEFINE_LAMP(room) { return 0; }\n", "room"),
        ("static DEFINE_LAMP(room) { return 0; }\n", "room"),
    ] {
        let source = format!("LAMP_API int before(int a) {{ return a; }}\n{source}");
        for path in ["src/lamp.c", "src/lamp.h"] {
            let read = extract_file(path, SourceLanguage::C, &source);
            for symbol in &read.symbols {
                assert!(
                    symbol.qualified_name == "before" || symbol.qualified_name == own,
                    "{source}: {}",
                    symbol.qualified_name
                );
            }
            assert!(
                read.symbols.len() == 2 || !read.diagnostics.is_empty(),
                "{source} lost {own} without a word"
            );
        }
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-73")]
#[test]
fn a_comment_above_a_macro_on_its_own_line_claims_nothing() {
    let source = concat!(
        "class Lamp {\n",
        "  // implements: FR-001-AC-1\n",
        "  Q_OBJECT\n",
        "  int level() { return 1; }\n",
        "  // implements: FR-001-AC-2\n",
        "  LAMP_INLINE int second() { return 1; }\n",
        "  Q_ENUM(Mode) // implements: FR-001-AC-3\n",
        "  int third() { return 1; }\n",
        "};\n",
    );
    assert_eq!(
        claims("src/lamp.hpp", source),
        expected_claims(&[("FR-001-AC-2", "Lamp.second")])
    );
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-57", "FR-051-AC-74")]
#[test]
fn a_file_that_reads_without_a_fault_is_not_read_again() {
    for path in header_paths() {
        let source = "struct lamp { int on; };\nMAYBE level(int a) { return a; }\n";
        assert_read(path, source, &[("lamp", 1), ("level", 2)], &[]);
    }
    // Read again, the constructor would start below `Q_OBJECT`.
    #[cfg(feature = "cpp-symbols")]
    assert_read(
        "src/lamp.hpp",
        "class Lamp {\n  Q_OBJECT\n  Lamp() { }\n};\n",
        &[("Lamp", 1), ("Lamp.Lamp", 2)],
        &[],
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-74")]
#[test]
fn a_reading_without_macros_that_loses_a_claim_is_dropped() {
    // The second reading would take the comment from the constructor.
    let source = concat!(
        "class Lamp {\n",
        "  // implements: FR-001-AC-1\n",
        "  Q_OBJECT\n",
        "  Lamp() { }\n",
        "};\n",
        "struct LAMP_API Fan { int on; };\n",
    );
    assert_read(
        "src/lamp.hpp",
        source,
        &[("Lamp", 1), ("Lamp.Lamp", 3)],
        &["unnamed-declaration:6"],
    );
    assert_eq!(
        claims("src/lamp.hpp", source),
        expected_claims(&[("FR-001-AC-1", "Lamp.Lamp")])
    );
}

#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-9", "FR-051-AC-74")]
#[test]
fn a_file_that_stays_unreadable_is_reported_at_the_cause_that_remains() {
    for path in header_paths() {
        let language = language_of(Path::new(path)).expect("a header");
        let source = "LAMP_API void f(int a);\nint g(int a);\nint broken(int = ;\n";
        let read = extract_file(path, language, source);
        assert!(read.symbols.is_empty(), "{path}");
        assert_eq!(read.diagnostics.len(), 1);
        assert_eq!(read.diagnostics[0].path, path);
        let reason = &read.diagnostics[0].reason;
        assert!(reason.starts_with("line 3: "), "{path}: {reason}");
    }
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
#[trace("FR-051-AC-62", "FR-051-AC-71", "FR-051-AC-74")]
#[test]
fn a_header_keeps_its_language_when_its_macros_are_read() {
    let kinds = |source: &str| {
        let read = extract_file("src/lamp.h", SourceLanguage::C, source);
        let tests = read
            .symbols
            .iter()
            .filter(|symbol| symbol.kind == SymbolKind::TestFunction)
            .count();
        (
            languages(&read),
            read.symbols.len(),
            tests,
            read.diagnostics.len(),
        )
    };
    // C reads it with a warning: it stays C, and the struct is listed too.
    let warned = "struct LAMP_API Lamp { int on; };\nint after(int b) { return b; }\n";
    assert_eq!(kinds(warned), (vec![SourceLanguage::C], 2, 0, 0));
    // A class without a base, alone and beside a function.
    let class = "class LAMP_API Lamp {\npublic:\n  int on() { return 1; }\n};\n";
    assert_eq!(kinds(class), (vec![SourceLanguage::Cpp], 2, 0, 0));
    let mixed = format!("LAMP_API int before(int a);\n{class}int after(int b) {{ return b; }}\n");
    assert_eq!(kinds(&mixed), (vec![SourceLanguage::Cpp], 3, 0, 0));
    // C reads it with a warning and without a symbol, so no id is at stake.
    let small = "class LAMP_API Lamp { int on; };\n";
    assert_eq!(kinds(small), (vec![SourceLanguage::Cpp], 1, 0, 0));
    // Neither grammar reads it directly: C goes first, and C++ where it finds more.
    let functions = "LAMP_API void f(int a) { }\nstruct __packed lamp { int on; };\n";
    assert_eq!(kinds(functions), (vec![SourceLanguage::C], 2, 0, 0));
    assert_eq!(kinds(EXPORTED_LAMP), (vec![SourceLanguage::Cpp], 3, 0, 0));
    // A Unity runner keeps its tests, whether C needs the second reading or not.
    let runner = concat!(
        "#include \"unity.h\"\n",
        "TEST_LOCAL void turns_on(void) { TEST_ASSERT(1); }\n",
        "int main(void) { UNITY_BEGIN(); RUN_TEST(turns_on); return UNITY_END(); }\n",
    );
    assert_eq!(kinds(runner), (vec![SourceLanguage::C], 2, 1, 0));
    let with_class = format!("{runner}struct LAMP_API Lamp {{ int on; }};\n");
    assert_eq!(kinds(&with_class), (vec![SourceLanguage::C], 3, 1, 0));
    let direct = with_class.replace("TEST_LOCAL ", "static ");
    assert_eq!(kinds(&direct), (vec![SourceLanguage::C], 3, 1, 0));
}

/// A class behind a macro is read on a small stack, however deep the text around
/// it nests.
#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-73", "FR-051-AC-75")]
#[test]
fn a_class_behind_a_macro_is_read_in_a_deep_header() {
    const CLASS: &str = "class LAMP_API Lamp : public Device { int on() { return 1; } };\n";
    let branches = "if (a) { a--; } else ".repeat(20_000);
    let cases = [
        // Below a deep function, at the bottom of nested scopes, and nested itself.
        (
            format!("inline int f(int a) {{\n{branches}{{ }}\nreturn 0; }}\n{CLASS}"),
            3,
        ),
        (
            format!(
                "{}\n{CLASS}{}\n",
                "namespace a { ".repeat(1000),
                "} ".repeat(1000)
            ),
            1002,
        ),
        (
            format!(
                "{}int on;{}\n",
                "class LAMP_API Lamp : public Device { ".repeat(1000),
                " };".repeat(1000)
            ),
            1000,
        ),
    ];
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            for path in cpp_header_paths() {
                let language = language_of(Path::new(path)).expect("a header");
                for (source, count) in &cases {
                    let read = extract_file(path, language, source);
                    assert!(read.diagnostics.is_empty(), "{path}: {count}");
                    assert_eq!(read.symbols.len(), *count, "{path}");
                }
            }
        })
        .expect("a thread starts")
        .join()
        .expect("each header is read");
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-104", "FR-051-AC-68")]
#[test]
fn unity_fixture_macros_are_read_without_expansion() {
    let source = "#include <unity_fixture.h>\nTEST_GROUP(Cart);\nTEST_SETUP(Cart) {}\nTEST_TEAR_DOWN(Cart) {}\nTEST(Cart,\n     Works)\n{\n}\nIGNORE_TEST(Cart, Later) {}\nTEST_GROUP_RUNNER(Cart) { RUN_TEST_CASE(Cart, Works); }\n";
    let extraction = extract_file("t/a.c", SourceLanguage::C, source);
    assert!(
        extraction.diagnostics.is_empty(),
        "{:?}",
        extraction.diagnostics
    );
    let symbols: Vec<_> = extraction
        .symbols
        .iter()
        .map(|s| (s.qualified_name.as_str(), s.kind, s.line, s.ignored))
        .collect();
    assert_eq!(
        symbols,
        [
            ("Cart.TEST_SETUP", SymbolKind::Function, 3, false),
            ("Cart.TEST_TEAR_DOWN", SymbolKind::Function, 4, false),
            ("Cart.Works", SymbolKind::TestFunction, 5, false),
            ("Cart.Later", SymbolKind::TestFunction, 9, true),
            ("Cart.TEST_GROUP_RUNNER", SymbolKind::Function, 10, false),
        ]
    );
    // A linkage guard around the definitions changes nothing (FR-051-AC-68).
    let guarded = source.replacen(
        "TEST_GROUP(Cart);\n",
        "TEST_GROUP(Cart);\n#ifdef __cplusplus\nextern \"C\" {\n#endif\n",
        1,
    ) + "#ifdef __cplusplus\n}\n#endif\n";
    let read = extract_file("t/a.c", SourceLanguage::C, &guarded);
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    let moved: Vec<_> = read
        .symbols
        .iter()
        .map(|s| (s.qualified_name.as_str(), s.kind, s.line - 3, s.ignored))
        .collect();
    assert_eq!(moved, symbols);
    // A file that defines the macro itself is told on which line.
    let own = extract_file(
        "t/a.c",
        SourceLanguage::C,
        "#include <unity_fixture.h>\n#undef TEST\nTEST(Cart, Works) {}\n",
    );
    assert!(own.symbols.is_empty(), "{:#?}", own.symbols);
    assert!(
        own.diagnostics.iter().any(|d| d
            .reason
            .contains("this file defines or undefines the macro itself on line 2")),
        "{:?}",
        own.diagnostics
    );
    // Without the include the file is unreadable, as before.
    let bare = extract_file("t/a.c", SourceLanguage::C, "TEST(Cart, Works) {}\n");
    assert!(bare.symbols.is_empty());
    assert!(!bare.diagnostics.is_empty());
}
