//! C and C++ source-symbol extraction contracts (FR-051).

use ix_trace_rs::trace;
use quire_rs::symbols::language_of;
#[cfg(any(feature = "c-symbols", feature = "cpp-symbols"))]
use quire_rs::symbols::{extract_file, SymbolKind};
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

#[trace("FR-051-AC-60")]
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

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-60")]
#[test]
fn unity_test_functions_are_local_to_the_c_file() {
    let first = extract_file(
        "tests/first.c",
        SourceLanguage::C,
        "struct Driver { int value; };\nvoid test_led_on(void) {}\nvoid helper(void) {}\nvoid run(void) { RUN_TEST(test_from_other_file); }\n",
    );
    let second = extract_file(
        "tests/second.c",
        SourceLanguage::C,
        "void test_led_off(void) {}\n",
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
            ("tests/first.c", "test_led_on"),
            ("tests/second.c", "test_led_off")
        ]
    );
    assert!(first
        .symbols
        .iter()
        .any(|symbol| symbol.kind == SymbolKind::Function && symbol.qualified_name == "helper"));
    assert!(first.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::Container && symbol.qualified_name == "Driver"
    }));
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-60")]
#[test]
fn cpp_google_test_macros_are_test_symbols_with_raw_names() {
    let source = "TEST(Lights, TurnsOn) {\n EXPECT_TRUE(true);\n}\nTEST_F(LightFixture, TurnsOff) {}\nnamespace room { class Lamp { void toggle() {} }; }\nvoid helper() {}\n";
    let extracted = extract_file("tests/light_test.cpp", SourceLanguage::Cpp, source);
    let tests = extracted
        .symbols
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::TestFunction)
        .map(|symbol| symbol.qualified_name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(tests, ["Lights.TurnsOn", "LightFixture.TurnsOff"]);
    assert!(extracted
        .symbols
        .iter()
        .any(|symbol| symbol.kind == SymbolKind::Function && symbol.qualified_name == "helper"));
    assert!(extracted.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::Container && symbol.qualified_name == "room.Lamp"
    }));
    assert!(extracted.symbols.iter().any(|symbol| {
        symbol.kind == SymbolKind::Function && symbol.qualified_name == "room.Lamp.toggle"
    }));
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
            "pattern": r"//\s*trace:\s*(.+)$"
        }]}
    }))
    .expect("C++ comment marker model");
    assert!(model.validate().is_empty());
    let source = concat!(
        "#define FAKE_TRACE \"// trace: FR-001-AC-2\"\n",
        "// trace: FR-001-AC-1\n",
        "TEST(Suite, Marked) { const char *text = \"// trace: FR-001-AC-3\"; }\n"
    );
    let extracted = extract_file("tests/markers.cpp", SourceLanguage::Cpp, source);
    let graph = bind(&extracted, &model);
    assert_eq!(graph.verifies.len(), 1);
    assert_eq!(graph.verifies[0].trace_id, "FR-001-AC-1");
    assert_eq!(graph.verifies[0].symbol, "Suite.Marked");
    let census = graph
        .binding_census
        .iter()
        .find(|entry| entry.language == "cpp")
        .expect("C++ evidence census");
    assert_eq!((census.candidates, census.tagged, census.bound), (1, 1, 1));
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
            "pattern": r"//\s*trace:\s*(.+)$"
        }]}
    }))
    .expect("C comment marker model");
    assert!(model.validate().is_empty());
    let source = concat!(
        "// trace: FR-001-AC-1\n",
        "void test_marked(void) { const char *decoy = \"// trace: FR-001-AC-2\"; }\n",
        "void test_unmarked(void) { const char *decoy = \"// trace: FR-001-AC-3\"; }\n"
    );
    let extracted = extract_file("tests/markers.c", SourceLanguage::C, source);
    let graph = bind(&extracted, &model);
    assert_eq!(graph.verifies.len(), 1);
    assert_eq!(graph.verifies[0].symbol, "test_marked");
    assert_eq!(graph.verifies[0].trace_id, "FR-001-AC-1");
    let census = graph
        .binding_census
        .iter()
        .find(|entry| entry.language == "c")
        .expect("C evidence census");
    assert_eq!((census.candidates, census.tagged, census.bound), (2, 1, 1));
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-9", "FR-051-AC-61")]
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
#[trace("FR-051-AC-9", "FR-051-AC-61")]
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
}
