//! Macro marks of C and C++: `NAME("id", ...);` above a definition (FR-051).

use ix_trace_rs::trace;
use quire_rs::traceability::TraceabilityModel;
use serde_json::{json, Value};

const IDS: &str = r#"\(\s*("[^"]*"(?:\s*,\s*"[^"]*")*)\s*\)\s*;"#;

fn forms(name: &str) -> Vec<Value> {
    ["c", "cpp"]
        .iter()
        .map(|language| {
            json!({"name": format!("{language}-{name}"), "language": language,
                "syntax": "c_macro", "pattern": format!("{name}{IDS}")})
        })
        .collect()
}

fn model(markers: Vec<Value>, implements: Vec<Value>) -> TraceabilityModel {
    serde_json::from_value(json!({
        "trace_tags": {"markers": markers, "implements": implements}
    }))
    .expect("the model deserializes")
}

#[trace("FR-051-AC-91")]
#[test]
fn a_macro_form_loads_for_c_and_cpp_only() {
    let loaded = model(forms("IX_TRACE"), forms("IX_IMPLEMENTS"));
    assert!(loaded.validate().is_empty(), "{:?}", loaded.validate());
    let written = serde_json::to_value(&loaded).unwrap();
    assert_eq!(
        written["trace_tags"]["implements"][0]["syntax"],
        json!("c_macro")
    );
    for language in ["rust", "python", "typescript", "shell"] {
        for section in ["markers", "implements"] {
            let refused = serde_json::from_value::<TraceabilityModel>(json!({
                "trace_tags": {section: [{"name": "odd-one", "language": language,
                    "syntax": "c_macro", "pattern": "X(.+)"}]}
            }));
            let error = refused.expect_err("another language").to_string();
            assert!(error.contains("odd-one"), "{error}");
        }
    }
}

#[cfg(all(feature = "c-symbols", feature = "cpp-symbols"))]
mod with_adapters {
    use std::time::{Duration, Instant};

    use quire_rs::symbols::trace::{bind, SymbolGraph};
    use quire_rs::symbols::{extract_file, SymbolExtraction};
    use quire_rs::traceability::SourceLanguage;

    use super::*;

    fn comment_forms(word: &str) -> Vec<Value> {
        ["c", "cpp"]
            .iter()
            .map(|language| {
                json!({"name": format!("{language}-{word}"), "language": language,
                    "syntax": "comment", "pattern": format!(r"//\s*{word}:\s*(FR-[0-9]+-AC-[0-9]+)$")})
            })
            .collect()
    }

    fn extract(path: &str, source: &str) -> SymbolExtraction {
        let language = if path.ends_with(".c") || path.ends_with(".h") {
            SourceLanguage::C
        } else {
            SourceLanguage::Cpp
        };
        let extracted = extract_file(path, language, source);
        assert!(
            extracted.diagnostics.is_empty(),
            "{source}\n{:?}",
            extracted.diagnostics
        );
        extracted
    }

    fn graph(path: &str, source: &str) -> SymbolGraph {
        let mut markers = forms("IX_TRACE");
        markers.extend(comment_forms("trace"));
        let mut implements = forms("IX_IMPLEMENTS");
        implements.extend(comment_forms("implements"));
        bind(&extract(path, source), &model(markers, implements))
    }

    /// `symbol id` of each `implements` relation.
    fn implements(path: &str, source: &str) -> Vec<String> {
        let mut found = graph(path, source)
            .implements
            .iter()
            .map(|relation| format!("{} {}", relation.symbol, relation.trace_id))
            .collect::<Vec<_>>();
        found.sort();
        found
    }

    /// `symbol id` of each `verifies` relation.
    fn verifies(path: &str, source: &str) -> Vec<String> {
        let mut found = graph(path, source)
            .verifies
            .iter()
            .map(|relation| format!("{} {}", relation.symbol, relation.trace_id))
            .collect::<Vec<_>>();
        found.sort();
        found
    }

    const MARK: &str = "IX_IMPLEMENTS(\"FR-001-AC-1\");\n";

    #[trace("FR-051-AC-91", "FR-051-AC-92")]
    #[test]
    fn a_mark_binds_the_definition_below_it() {
        for (path, below, symbol) in [
            ("a.c", "int load(void) { return 1; }\n", "load"),
            ("a.c", "static char *name(int id) { return 0; }\n", "name"),
            ("a.c", "struct lamp { int on; };\n", "lamp"),
            ("a.c", "union cell { int a; char b; };\n", "cell"),
            ("a.c", "enum color { RED, BLUE };\n", "color"),
            ("a.c", "typedef struct { int on; } lamp_t;\n", "lamp_t"),
            ("a.c", "typedef struct lamp { int on; } lamp_t;\n", "lamp"),
            ("a.c", "static struct lamp { int on; } one;\n", "lamp"),
            ("a.h", "struct lamp { int on; };\n", "lamp"),
            ("a.cpp", "class Lamp { int on; };\n", "Lamp"),
            ("a.cpp", "void Lamp::press(int n) { }\n", "Lamp.press"),
            (
                "a.cpp",
                "template <class T> T load(T v) { return v; }\n",
                "load",
            ),
            ("a.cpp", "extern \"C\" int load() { return 1; }\n", "load"),
            ("a.cpp", "enum class Color { Red, Blue };\n", "Color"),
            ("a.cpp", "namespace room { }\n", "room"),
        ] {
            let expected = [format!("{symbol} FR-001-AC-1")];
            for between in ["", "\n", "// why\n", "/* a\n b */\n\n"] {
                let source = format!("int before;\n{MARK}{between}{below}");
                assert_eq!(implements(path, &source), expected, "{source}");
            }
            assert_eq!(implements(path, &format!("{MARK}{below}")), expected);
            let crlf = format!("{MARK}{below}").replace('\n', "\r\n");
            assert_eq!(implements(path, &crlf), expected, "{crlf:?}");
        }
        let definition = "struct lamp { int on; } make(void) { struct lamp l; return l; }\n";
        assert_eq!(
            implements("a.c", &format!("{MARK}{definition}")),
            ["make FR-001-AC-1"]
        );
    }

    const CLASS: &str = "namespace room {\nMARK1\nclass Lamp : public Device {\nMARK2\n  Lamp() { }\npublic:\nMARK3\nMARK4\n  void press(int n) { count += n; }\n  int count;\nMARK5\n  struct Bulb { int watt; };\nprivate:\nMARK6\n  int peek() const;\nMARK7\n};\n}\n";

    #[trace("FR-051-AC-92", "FR-051-AC-93")]
    #[test]
    fn marks_in_a_class_body_bind_its_members_and_leave_the_class_readable() {
        let fill = |mark: &dyn Fn(usize) -> String| {
            (1..=7).fold(CLASS.to_owned(), |text, n| {
                text.replace(&format!("MARK{n}"), &mark(n))
            })
        };
        let marked = fill(&|n| format!("IX_IMPLEMENTS(\"FR-001-AC-{n}\");"));
        let plain = fill(&|_| String::new());
        let expected = [
            "room.Lamp FR-001-AC-1",
            "room.Lamp.Bulb FR-001-AC-5",
            "room.Lamp.Lamp FR-001-AC-2",
            "room.Lamp.press FR-001-AC-3",
            "room.Lamp.press FR-001-AC-4",
        ];
        let places = |path, source| {
            extract(path, source)
                .symbols
                .iter()
                .map(|s| (s.id.clone(), s.line, s.column, s.end_line))
                .collect::<Vec<_>>()
        };
        for path in ["a.cpp", "a.hpp", "a.h"] {
            assert_eq!(implements(path, &marked), expected, "{path}");
            assert_eq!(places(path, &marked), places(path, &plain), "{path}");
        }
    }

    #[trace("FR-051-AC-91", "FR-051-AC-92")]
    #[test]
    fn a_mark_binds_a_test_of_each_framework() {
        let unity = "#include \"unity.h\"\nIX_TRACE(\"FR-001-AC-1\", \"TC-041\");\nvoid test_one(void) { }\nIX_TRACE(\"FR-001-AC-2\");\nvoid helper(void) { }\nIX_IMPLEMENTS(\"FR-001-AC-3\");\nvoid test_two(void) { }\nint main(void) { UNITY_BEGIN(); RUN_TEST(test_one); RUN_TEST(test_two); return UNITY_END(); }\n";
        assert_eq!(
            verifies("t.c", unity),
            ["test_one FR-001-AC-1", "test_one TC-041"]
        );
        assert_eq!(implements("t.c", unity), Vec::<String>::new());
        for (include, test, name) in [
            ("gtest/gtest.h", "TEST(Cart, Empty)", "Cart.Empty"),
            ("gtest/gtest.h", "TEST_F(Cart, Empty)", "Cart.Empty"),
            ("gtest/gtest.h", "TEST_P(Cart, Empty)", "Cart.Empty"),
            ("CppUTest/TestHarness.h", "TEST(Cart, Empty)", "Cart.Empty"),
        ] {
            let other = test.replace("Empty", "Other");
            let source = format!("#include <{include}>\nnamespace a {{\nIX_TRACE(\"FR-001-AC-1\");\nIX_TRACE(\n  \"TC-041\", // \"TC-042\"\n  \"TC-043\"\n);\n{test} {{ }}\n}}\n{other} {{ }}\n");
            let found = verifies("t.cpp", &source);
            assert_eq!(
                found,
                ["FR-001-AC-1", "TC-041", "TC-043"].map(|id| format!("{name} {id}")),
                "{source}"
            );
        }
    }

    #[trace("FR-051-AC-91", "FR-051-AC-92")]
    #[test]
    fn text_that_is_no_mark_of_the_definition_binds_nothing() {
        let seventeen = vec!["\"FR-001-AC-1\""; 17].join(", ");
        let sixteen = vec!["\"FR-001-AC-1\""; 16].join(", ");
        assert_eq!(
            implements(
                "a.c",
                &format!("IX_IMPLEMENTS({sixteen});\nvoid f(void) {{ }}\n")
            )
            .len(),
            1
        );
        for above in [
            "// IX_IMPLEMENTS(\"FR-001-AC-1\");\n",
            "/*\nIX_IMPLEMENTS(\"FR-001-AC-1\");\n*/\n",
            "const char *s = \"IX_IMPLEMENTS(\\\"FR-001-AC-1\\\");\";\n",
            "#define M IX_IMPLEMENTS(\"FR-001-AC-1\");\n",
            "#define M \\\nIX_IMPLEMENTS(\"FR-001-AC-1\");\n",
            "// old \\\nIX_IMPLEMENTS(\"FR-001-AC-1\");\n",
            "// old \\\r\nIX_IMPLEMENTS(\"FR-001-AC-1\");\n",
            "#define X 1 // old \\\nIX_IMPLEMENTS(\"FR-001-AC-1\");\n",
            "IX_IMPLEMENTS(FR_001);\n",
            "IX_IMPLEMENTS(\"\");\n",
            "MY_IX_IMPLEMENTS(\"FR-001-AC-1\");\n",
            "OTHER(\"FR-001-AC-1\");\n",
            "IX_TRACE(\"FR-001-AC-1\");\n",
            "IX_IMPLEMENTS(\"FR-001-AC-1\");\nint g(void);\n",
            "IX_IMPLEMENTS(\"FR-001-AC-1\");\nstruct lamp;\n",
            "IX_IMPLEMENTS(\"FR-001-AC-1\");\nint count;\n",
            "IX_IMPLEMENTS(\"FR-001-AC-1\");\n#define N 1\n",
            "int g(void) {\nIX_IMPLEMENTS(\"FR-001-AC-1\");\nreturn 1; }\n",
            &format!("IX_IMPLEMENTS({seventeen});\n"),
        ] {
            for path in ["a.c", "a.cpp"] {
                let source = format!("{above}void f(void) {{ }}\n");
                assert_eq!(implements(path, &source), Vec::<String>::new(), "{source}");
            }
        }
    }

    #[trace("FR-051-AC-91")]
    #[test]
    fn a_name_with_a_lower_case_letter_is_no_mark() {
        let model = model(Vec::new(), forms("Ix_Implements"));
        let extraction = extract("a.c", "Ix_Implements(\"FR-001-AC-1\");\nvoid f(void) { }\n");
        assert!(bind(&extraction, &model).implements.is_empty());
    }

    // `} NAME(..);` names the declarator of the type above it.
    #[trace("FR-051-AC-91")]
    #[test]
    fn a_call_on_the_line_of_a_closing_brace_is_no_mark() {
        let source = "struct s { int a; } IX_IMPLEMENTS(\"FR-001-AC-1\");\nvoid f(void) { }\n";
        let model = model(Vec::new(), forms("IX_IMPLEMENTS"));
        // Not C without the macro, so the file is reported unread as well.
        for (path, language) in [("a.c", SourceLanguage::C), ("a.cpp", SourceLanguage::Cpp)] {
            let extraction = extract_file(path, language, source);
            assert!(bind(&extraction, &model).implements.is_empty(), "{path}");
        }
    }

    #[trace("FR-051-AC-91")]
    #[test]
    fn a_pattern_that_matches_a_part_of_a_mark_binds_nothing_and_is_reported() {
        let partial = vec![json!({"name": "part", "language": "c", "syntax": "c_macro",
            "pattern": r#"IX_IMPLEMENTS\("([^"]+)""#})];
        let extracted = extract("a.c", &format!("{MARK}void f(void) {{ }}\n"));
        let graph = bind(&extracted, &model(Vec::new(), partial));
        assert!(graph.implements.is_empty());
        let [finding] = graph.partial_syntax_matches.as_slice() else {
            panic!("one finding: {:?}", graph.partial_syntax_matches);
        };
        assert_eq!(finding.attribute, MARK.trim_end());
        assert_eq!((finding.symbol.as_str(), finding.line), ("f", 1));
    }

    #[trace("FR-051-AC-92")]
    #[test]
    fn a_broken_test_body_takes_the_marks_of_that_test_only() {
        let source = "#include <gtest/gtest.h>\nIX_TRACE(\"FR-001-AC-1\");\nTEST(A, Broken) { int x = ; }\nIX_TRACE(\"FR-001-AC-2\");\nTEST(A, Sound) { }\n";
        assert_eq!(verifies("t.cpp", source), ["A.Sound FR-001-AC-2"]);
    }

    #[trace("FR-051-AC-93")]
    #[test]
    fn comment_forms_bind_as_before_and_through_the_marks() {
        let source = "// implements: FR-001-AC-1\nIX_IMPLEMENTS(\"FR-001-AC-2\");\n// implements: FR-001-AC-3\nvoid f(void) { }\n// implements: FR-001-AC-4\nint count;\nvoid g(void) { }\n// implements: FR-001-AC-5\nvoid h(void) { }\n// implements: FR-001-AC-6\n\nIX_IMPLEMENTS(\"FR-001-AC-7\");\nvoid k(void) { }\n";
        for path in ["a.c", "a.cpp"] {
            assert_eq!(
                implements(path, source),
                [
                    "f FR-001-AC-1",
                    "f FR-001-AC-2",
                    "f FR-001-AC-3",
                    "h FR-001-AC-5",
                    "k FR-001-AC-7"
                ]
            );
        }
        let only_comments = model(Vec::new(), comment_forms("implements"));
        let bound = bind(&extract("a.c", source), &only_comments).implements;
        assert_eq!(bound.len(), 2);
        // A macro that no declared form reads ends the block as other code does.
        for between in [
            "MODULE_LICENSE(\"GPL\");\n",
            "IX_IMPLEMENTS(\"FR-001-AC-2\");\nMODULE_LICENSE(\"GPL\");\n",
        ] {
            let source = format!("// implements: FR-001-AC-1\n{between}void f(void) {{ }}\n");
            for path in ["a.c", "a.cpp"] {
                assert!(
                    !implements(path, &source).contains(&"f FR-001-AC-1".to_owned()),
                    "{source}"
                );
            }
            let source = source
                .replace("implements:", "trace:")
                .replace("void f(void)", "TEST(A, B)");
            let source = format!("#include <gtest/gtest.h>\n{source}");
            assert_eq!(verifies("t.cpp", &source), Vec::<String>::new(), "{source}");
        }
    }

    #[trace("FR-051-AC-93")]
    #[test]
    fn a_comment_above_a_mark_binds_whatever_stands_before_it() {
        let claim = "// implements: FR-001-AC-2\n";
        let f = "void f() { }\n";
        for (before, after) in [
            ("int g() { return 1; }\n", ""),
            ("int A::g() const { return 1; }\n", ""),
            ("void g() noexcept { }\n", ""),
            ("namespace room { }\n", ""),
            ("extern \"C\" {\nvoid g() { }\n}\n", ""),
            ("DECLARE_THING(foo)\n", ""),
            ("begin_decls\n", ""),
            ("class A {\n  int g() const { return 1; }\n", "};\n"),
            ("class A : B {\n  void g() override { }\n", "};\n"),
            ("class A {\n  Q_OBJECT\n", "};\n"),
        ] {
            let source = format!("{before}{claim}{MARK}{f}{after}");
            let symbol = if after.is_empty() { "f" } else { "A.f" };
            assert_eq!(
                implements("a.cpp", &source),
                ["FR-001-AC-1", "FR-001-AC-2"].map(|id| format!("{symbol} {id}")),
                "{source}"
            );
        }
        for before in ["int g() const { return 1; }\n", "DECLARE_THING(foo)\n"] {
            let source = format!(
                "#include <gtest/gtest.h>\n{before}// trace: FR-001-AC-2\nIX_TRACE(\"FR-001-AC-1\");\nTEST(A, B) {{ }}\n"
            );
            assert_eq!(
                verifies("t.cpp", &source),
                ["A.B FR-001-AC-1", "A.B FR-001-AC-2"],
                "{source}"
            );
        }
    }

    #[trace("FR-051-AC-91", "FR-051-AC-93")]
    #[test]
    fn a_mark_after_a_line_without_a_semicolon_leaves_the_file_readable() {
        for (path, before, after, symbol) in [
            ("a.c", "module_init(foo)\n", "", "f"),
            ("a.c", "begin_decls\n", "", "f"),
            ("a.c", "MODULE_INIT(foo)\n", "", "f"),
            ("a.h", "begin_decls\n", "", "f"),
            ("a.cpp", "class A {\n  declare_thing(foo)\n", "};\n", "A.f"),
        ] {
            let definition = format!("void f(void) {{ }}\n{after}");
            let marked = format!("{before}{MARK}{definition}");
            let plain = format!("{before}\n{definition}");
            assert_eq!(implements(path, &marked), [format!("{symbol} FR-001-AC-1")]);
            let places = |source| {
                extract(path, source)
                    .symbols
                    .iter()
                    .map(|s| (s.id.clone(), s.line, s.column, s.end_line))
                    .collect::<Vec<_>>()
            };
            assert_eq!(places(&marked), places(&plain), "{marked}");
        }
    }

    #[trace("FR-051-AC-93")]
    #[test]
    fn a_mark_works_beside_macro_names_and_the_linkage_guard() {
        let class = format!(
            "class LAMP_API Lamp : public Device {{\n  Q_OBJECT\n{MARK}  void press() {{ }}\n}};\n"
        );
        assert_eq!(implements("a.cpp", &class), ["Lamp.press FR-001-AC-1"]);
        let guarded = format!("#ifdef __cplusplus\nextern \"C\" {{\n#endif\n{MARK}static inline int one(void) {{ return 1; }}\n#ifdef __cplusplus\n}}\n#endif\n");
        assert_eq!(implements("a.h", &guarded), ["one FR-001-AC-1"]);
    }

    #[trace("FR-051-AC-93")]
    #[test]
    fn a_macro_call_that_is_part_of_a_statement_stays_in_the_text() {
        for body in [
            "if (a)\n    LOG(\"x\");\n  else\n    LOG(\"y\");",
            "for (;; LOG(\"x\")) { }",
            "const char *s =\n    TEXT(\"x\");",
            "struct lamp { int on; } LAMP(\"x\");",
            "IF_DEBUG\n  LOG(\"x\");",
            "struct lamp { int on; }\n  LAMP(\"x\");",
            "if (a) { } else\n    LOG(\"x\");",
        ] {
            let source = format!("#include <gtest/gtest.h>\nIX_TRACE(\"FR-001-AC-1\");\nTEST(A, B) {{\n  {body}\n}}\n");
            assert_eq!(verifies("t.cpp", &source), ["A.B FR-001-AC-1"], "{source}");
        }
    }

    /// Extracting `source(before)` takes time in proportion to its length, as
    /// with `int q;`, after which a mark leaves no semicolon in the text. Each
    /// of the `functions` is bound by its mark and by the comment above it.
    fn reads_in_linear_time(before: &str, functions: usize, source: impl Fn(&str) -> String) {
        let timed = |text: &str| {
            let started = Instant::now();
            let extracted = extract("a.cpp", text);
            (started.elapsed(), extracted)
        };
        let (control, _) = timed(&source("int q;\n"));
        let (taken, extracted) = timed(&source(before));
        assert!(
            taken < control * 5 + Duration::from_secs(2),
            "{taken:?} against {control:?}"
        );
        let mut forms = forms("IX_IMPLEMENTS");
        forms.extend(comment_forms("implements"));
        let bound = bind(&extracted, &model(Vec::new(), forms)).implements;
        assert_eq!(bound.len(), 2 * functions);
    }

    #[trace("FR-051-AC-75", "FR-051-AC-93")]
    #[test]
    fn marks_in_deeply_nested_blocks_are_read_in_linear_time() {
        const LEVELS: usize = 8_000;
        reads_in_linear_time("DECLARE_THING(foo)\n", LEVELS, |before| {
            let open = (0..LEVELS)
                .map(|n| {
                    format!("extern \"C\" {{\n{before}// implements: FR-001-AC-2\n{MARK}void f{n}() {{ }}\n")
                })
                .collect::<String>();
            open + &"}\n".repeat(LEVELS)
        });
    }

    #[trace("FR-051-AC-75", "FR-051-AC-93")]
    #[test]
    fn many_comment_lines_above_a_mark_are_read_in_linear_time() {
        let notes = "// note\n".repeat(20_000);
        reads_in_linear_time("begin_decls\n", 1, |before| {
            format!("{before}// implements: FR-001-AC-2\n{notes}{MARK}void f() {{ }}\n")
        });
    }
}
