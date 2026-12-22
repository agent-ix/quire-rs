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
    assert_eq!(duplicate.diagnostics.len(), 1);
    assert!(duplicate.symbols.is_empty());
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
        "TEST_GROUP(Lamps) { void setup() {} };\n",
        "TEST_GROUP_BASE(OtherLamps, Base) { void teardown() {} };\n",
        "TEST(Lamps, TurnsOn) { CHECK(true); }\n",
        "TEST(DISABLED_Lamps, TurnsLater) { CHECK(true); }\n",
        "TEST_GROUP(Malformed, Extra) { void prepare() {} };\n",
        "IGNORE_TEST(Lamps, TurnsOff) { CHECK(false); }\n",
        "namespace room { class Lamp { public: void on(); void off(); }; }\n",
        "void room::Lamp::on() {}\nvoid room::Lamp::off() {}\n",
        "void room :: Lamp :: spaced ( ) {}\n",
        "void ordinary() { TEST(Fake, NotADeclaration); }\n"
    );
    let extracted = extract_file("tests/lamp.cpp", SourceLanguage::Cpp, source);
    assert!(
        extracted.diagnostics.is_empty(),
        "{:#?}",
        extracted.diagnostics
    );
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

/// A file whose symbols are `names`, with one `unnamed-declaration` warning for
/// each of `lines` and nothing else.
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
fn assert_unnamed(path: &str, source: &str, names: &[(&str, usize)], lines: &[usize]) {
    let language = language_of(Path::new(path)).expect("a supported extension");
    let extracted = extract_file(path, language, source);
    let read = extracted
        .symbols
        .iter()
        .map(|symbol| (symbol.qualified_name.as_str(), symbol.line))
        .collect::<Vec<_>>();
    assert_eq!(read, names);
    let reports = extracted
        .diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic.path, path);
            assert_eq!(
                diagnostic.severity,
                quire_rs::symbols::DiagnosticSeverity::Warning
            );
            let (head, _) = diagnostic
                .reason
                .split_once(" no function name")
                .expect("an unnamed-declaration reason");
            head.to_owned()
        })
        .collect::<Vec<_>>();
    let expected = lines
        .iter()
        .map(|line| format!("unnamed-declaration: {path}:{line}"))
        .collect::<Vec<_>>();
    assert_eq!(reports, expected);
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-67")]
#[test]
fn a_cpp_definition_without_a_name_is_reported_and_the_rest_is_read() {
    assert_unnamed(
        "src/unnamed.cpp",
        concat!(
            "int before(int id) { return id; }\n",
            "decltype(before)::hidden(int id) { }\n",
            "auto [first, second](int id) { return id; }\n",
            "int after(int id) { return id; }\n",
        ),
        &[("before", 1), ("after", 4)],
        &[2, 3],
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-67")]
#[test]
fn a_c_body_without_a_definition_is_reported_and_the_rest_is_read() {
    assert_unnamed(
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
        &[4],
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
