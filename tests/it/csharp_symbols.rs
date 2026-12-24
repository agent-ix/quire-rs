//! C# symbols and attribute marks (FR-051-AC-94 to AC-97).

use ix_trace_rs::trace;
use quire_rs::symbols::extract_file;
use quire_rs::traceability::{SourceLanguage, TraceabilityModel};
use serde_json::{json, Value};

/// The form that a module declares for the mark `name`.
fn form(name: &str) -> Value {
    let id =
        "[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*";
    json!({"name": format!("csharp-{name}"), "language": "csharp", "syntax": "csharp_attribute",
        "pattern": format!(
            r#"\A(?:(?:global::)?Marks\.)?{name}(?:Attribute)?\s*\(\s*("{id}"(?:\s*,\s*"{id}")*)\s*\)\z"#),
        "template": format!("[{name}({{ids}})]")})
}

fn model(markers: Vec<Value>, implements: Vec<Value>) -> TraceabilityModel {
    serde_json::from_value(json!({
        "trace_tags": {"markers": markers, "implements": implements}
    }))
    .expect("the model deserializes")
}

#[trace("FR-051-AC-95")]
#[test]
fn an_attribute_form_loads_for_csharp_only_and_csharp_takes_no_other() {
    let loaded = model(vec![form("Trace")], vec![form("Implements")]);
    assert!(loaded.validate().is_empty(), "{:?}", loaded.validate());
    for section in ["markers", "implements"] {
        for language in ["rust", "python", "typescript", "c", "cpp", "shell", "ada"] {
            let error = serde_json::from_value::<TraceabilityModel>(json!({
                "trace_tags": {section: [{"name": "odd-one", "language": language,
                    "syntax": "csharp_attribute", "pattern": "X(.+)"}]}
            }))
            .expect_err("another language")
            .to_string();
            assert!(error.contains("odd-one"), "{error}");
        }
        serde_json::from_value::<TraceabilityModel>(json!({
            "trace_tags": {section: [{"name": "odd-one", "language": "csharp",
                "syntax": "comment", "pattern": "X(.+)"}]}
        }))
        .expect_err("a comment form");
        let without: TraceabilityModel = serde_json::from_value(json!({
            "trace_tags": {section: [{"name": "odd-one", "language": "csharp",
                "pattern": "X(.+)"}]}
        }))
        .unwrap();
        let faults = format!("{:?}", without.validate());
        assert!(
            faults.contains("odd-one") && faults.contains("csharp_attribute"),
            "{faults}"
        );
    }
}

#[cfg(not(feature = "csharp-symbols"))]
#[trace("FR-051-AC-94", "FR-051-AC-29")]
#[test]
fn a_build_without_the_feature_records_csharp_as_unavailable() {
    let extraction = extract_file("src/P.cs", SourceLanguage::Csharp, "class P { }\n");
    assert_eq!(extraction.symbols, Vec::new());
    assert_eq!(extraction.unavailable_languages, [SourceLanguage::Csharp]);
}

#[cfg(feature = "csharp-symbols")]
mod with_adapter {
    use std::time::{Duration, Instant};

    use quire_rs::symbols::trace::{bind, SymbolGraph};
    use quire_rs::symbols::{SymbolExtraction, SymbolKind};

    use super::*;

    fn read(source: &str) -> SymbolExtraction {
        extract_file("src/P.cs", SourceLanguage::Csharp, source)
    }

    fn graph(source: &str) -> SymbolGraph {
        let extraction = read(source);
        assert_eq!(extraction.unread_sources(), [], "{source}");
        bind(
            &extraction,
            &model(vec![form("Trace")], vec![form("Implements")]),
        )
    }

    /// Each claim as `<relation> <symbol> <id>`.
    fn claims(source: &str) -> Vec<String> {
        let graph = graph(source);
        let tests = graph.verifies.iter();
        let code = graph.implements.iter();
        let mut claims: Vec<String> = tests
            .map(|claim| format!("T {} {}", claim.symbol, claim.trace_id))
            .chain(code.map(|claim| format!("I {} {}", claim.symbol, claim.trace_id)))
            .collect();
        claims.sort();
        claims
    }

    fn unread(source: &str) -> usize {
        let extraction = read(source);
        assert_eq!(extraction.symbols, [], "{source}");
        extraction.unread_sources().len()
    }

    #[trace("FR-051-AC-94")]
    #[test]
    fn each_declaration_is_a_symbol_under_the_names_around_it() {
        let source = r#"using System;
namespace Plant.Core;
public delegate void Changed(int level);
interface IPump { void Start(); }
enum Mode { Off, On }
record Reading(int Level);
record struct Point { }
struct Tank { }
public sealed class Pump<T> : IPump where T : new()
{
    int level;
    static Pump() { }
    ~Pump() { }
    void IPump.Start() { int Half() => level / 2; }
    public int Level { get => level; set { level = value; } }
    public int this[int at] => at;
    public event Action Emptied { add { } remove { } }
    public static Pump<T> operator +(Pump<T> a, Pump<T> b) => a;
    public static implicit operator int(Pump<T> a) => a.level;
    class Valve { [Fact] public void Closes() { } }
}
static class Extra { extension(string s) { public int Size() => 1; } }
"#;
        let extraction = read(source);
        let found: Vec<(&str, &str, usize)> = extraction
            .symbols
            .iter()
            .map(|s| (s.qualified_name.as_str(), s.kind.as_str(), s.line))
            .collect();
        assert_eq!(
            found,
            [
                ("Plant.Core", "container", 2),
                ("Plant.Core.Changed", "function", 3),
                ("Plant.Core.IPump", "container", 4),
                ("Plant.Core.IPump.Start", "function", 4),
                ("Plant.Core.Mode", "container", 5),
                ("Plant.Core.Reading", "container", 6),
                ("Plant.Core.Point", "container", 7),
                ("Plant.Core.Tank", "container", 8),
                ("Plant.Core.Pump", "container", 9),
                ("Plant.Core.Pump.Pump", "function", 12),
                ("Plant.Core.Pump.~Pump", "function", 13),
                ("Plant.Core.Pump.IPump.Start", "function", 14),
                ("Plant.Core.Pump.IPump.Start.Half", "function", 14),
                ("Plant.Core.Pump.Level", "function", 15),
                ("Plant.Core.Pump.this", "function", 16),
                ("Plant.Core.Pump.Emptied", "function", 17),
                ("Plant.Core.Pump.operator +", "function", 18),
                ("Plant.Core.Pump.operator int", "function", 19),
                ("Plant.Core.Pump.Valve", "container", 20),
                ("Plant.Core.Pump.Valve.Closes", "test_function", 20),
                ("Plant.Core.Extra", "container", 22),
                ("Plant.Core.Extra.Size", "function", 22),
            ]
        );
        let nested = read("namespace A { namespace B.C { class D { } } }\n");
        assert_eq!(nested.symbols[2].qualified_name, "A.B.C.D");
    }

    #[trace("FR-051-AC-94")]
    #[test]
    fn a_method_with_a_test_attribute_and_nothing_else_is_a_test() {
        let kind = |attribute: &str, member: &str| {
            let extraction = read(&format!("class P\n{{\n    {attribute}\n    {member}\n}}\n"));
            extraction.symbols[1].kind == SymbolKind::TestFunction
        };
        for attribute in [
            "[Fact]",
            "[Theory]",
            "[Test]",
            "[TestCase(1)]",
            "[TestCase<int>(1)]",
            "[NUnit.Framework.TestCase<int, string>(1, \"a\")]",
            "[TestCaseSource(nameof(P))]",
            "[TestMethod]",
            "[DataTestMethod]",
            "[FactAttribute]",
            "[Xunit.Fact]",
            "[global::Xunit.FactAttribute(DisplayName = \"a\")]",
            "[Category(\"a\"), Fact]",
            "[Category(\"a\")]\n    [Fact]",
        ] {
            assert!(kind(attribute, "public void M() { }"), "{attribute}");
        }
        for attribute in [
            "[SkippableFact]",
            "[Fact.Other]",
            "[fact]",
            "[TestFixture]",
            "[SetUp]",
            "[Category(\"Fact\")]",
            "[Category<Fact>]",
            "[return: Fact]",
            "// [Fact]",
            "/* [Fact] */",
        ] {
            assert!(!kind(attribute, "public void M() { }"), "{attribute}");
        }
        assert!(!kind("[Fact]", "public int M => 1;"));
        assert!(!kind("[Test]", "class M { }"));
    }

    #[trace("FR-051-AC-94", "FR-051-AC-27")]
    #[test]
    fn a_test_that_no_run_starts_is_ignored() {
        let ignored = |outer: &str, attribute: &str| {
            let source =
                format!("{outer} class P {{ class Q {{ {attribute} void M() {{ }} }} }}\n");
            read(&source).symbols[2].ignored
        };
        assert!(ignored("", "[Fact(Skip = \"slow\")]"));
        assert!(ignored("", "[Theory(DisplayName = \"a\", Skip = Reason)]"));
        assert!(ignored("", "[Test, Ignore(\"slow\")]"));
        assert!(ignored("[Ignore]", "[TestMethod]"));
        assert!(!ignored("", "[Fact]"));
        assert!(!ignored("", "[Fact(Skip = null)]"));
        assert!(!ignored("", "[Fact(Skip = \"a\", SkipWhen = \"B\")]"));
        assert!(!ignored("", "[Fact(DisplayName = \"Skip\")]"));
        let backed = graph("class P { [Fact(Skip = \"a\"), Trace(\"FR-1\")] void M() { } }\n");
        assert!(backed.verifies[0].ignored);
    }

    #[trace("FR-051-AC-95")]
    #[test]
    fn a_mark_binds_the_declaration_that_carries_it() {
        let source = r#"namespace Plant;
[Implements("FR-1-AC-1"), Serializable]
// between
[global::Marks.ImplementsAttribute("FR-1-AC-2")]
public class Pump
{
    [Implements("FR-2")] public Pump() { }
    [Implements ("FR-3", "FR-4")] public int Level { get; set; }
    [Implements
        ( "FR-5" ,
          "FR-6" )]
    public void Start() { [Implements("FR-7")] int Half() => 1; }
    [Fact, Trace("FR-8")] public void Starts() { }
    [Trace("FR-9")]
    [Marks.Trace("TC-1")]
    [TestCase<int>(1)]
    public void Stops() { }
}
[Implements("FR-10")] delegate void Changed();
"#;
        assert_eq!(
            claims(source),
            [
                "I Plant.Changed FR-10",
                "I Plant.Pump FR-1-AC-1",
                "I Plant.Pump FR-1-AC-2",
                "I Plant.Pump.Level FR-3",
                "I Plant.Pump.Level FR-4",
                "I Plant.Pump.Pump FR-2",
                "I Plant.Pump.Start FR-5",
                "I Plant.Pump.Start FR-6",
                "I Plant.Pump.Start.Half FR-7",
                "T Plant.Pump.Starts FR-8",
                "T Plant.Pump.Stops FR-9",
                "T Plant.Pump.Stops TC-1",
            ]
        );
    }

    #[trace("FR-051-AC-95")]
    #[test]
    fn a_mark_on_the_other_kind_or_in_another_place_binds_nothing() {
        let none: [&str; 0] = [];
        for member in [
            "[Trace(\"FR-1\")] void M() { }",
            "[SkippableFact, Trace(\"FR-1\")] void M() { }",
            "[Fact, Implements(\"FR-1\")] void M() { }",
            "[Fact, method: Trace(\"FR-1\")] void M() { }",
            "[method: Implements(\"FR-1\")] void M() { }",
            "[return: Implements(\"FR-1\")] int M() => 1;",
            "[/* why */ return: Implements(\"FR-1\")] int M() => 1;",
            "[ // why\n return: Implements(\"FR-1\")] int M() => 1;",
            "int M { [Implements(\"FR-1\")] get; }",
            "void M([Implements(\"FR-1\")] int a) { }",
            "void M() { var f = [Implements(\"FR-1\")] (int x) => x; }",
            "[Implements(\"FR-1\")] int field;",
            "enum E { [Implements(\"FR-1\")] A }",
            "[Implements(\"FR-1\", nameof(P))] void M() { }",
            "[Implements(\"FR-1\" /* \"FR-2\" */)] void M() { }",
            "[Implements(@\"FR-1\")] void M() { }",
            "[NotImplements(\"FR-1\")] void M() { }",
            "// [Implements(\"FR-1\")]\n void M() { }",
            "/// <summary>[Implements(\"FR-1\")]</summary>\n void M() { }",
            "/* [Implements(\"FR-1\")] */ void M() { }",
            "[Fact] void M() { /* [Trace(\"FR-1\")] */ }",
            "string s = \"[Implements(\\\"FR-1\\\")]\"; void M() { }",
            "string s = @\"\n[Implements(\"\"FR-1\"\")]\n\"; void M() { }",
            "string s = \"\"\"\n  [Implements(\"FR-1\")]\n  \"\"\"; void M() { }",
        ] {
            // A list cannot give one of its attributes a target.
            let source = format!("class P\n{{\n{member}\n}}\n");
            if member.contains(", method:") {
                assert_eq!(unread(&source), 1);
            } else {
                assert_eq!(claims(&source), none, "{member}");
            }
        }
    }

    #[trace("FR-051-AC-95", "FR-062-AC-25")]
    #[test]
    fn a_pattern_must_match_the_whole_attribute() {
        let open = |name: &str| {
            json!({"name": "open", "language": "csharp", "syntax": "csharp_attribute",
                "pattern": format!(r#"{name}\(\s*("[^"]*")"#)})
        };
        let source = "class P { [Fact, Trace(\"FR-1\", X)] void M() { } [Implements(\"FR-2\", X)] void N() { } }\n";
        let graph = bind(
            &read(source),
            &model(vec![open("Trace")], vec![open("Implements")]),
        );
        assert_eq!(graph.verifies, []);
        assert_eq!(graph.implements, []);
        assert_eq!(graph.partial_syntax_matches.len(), 1);
        assert_eq!(graph.partial_syntax_matches[0].symbol, "P.N");
    }

    #[trace("FR-051-AC-96")]
    #[test]
    fn a_branch_that_no_build_compiles_binds_nothing() {
        let test = |id: &str| format!("[Fact, Trace(\"{id}\")] void T{}() {{ }}\n", &id[3..]);
        let (a, b, c) = (test("FR-1"), test("FR-2"), test("FR-3"));
        let bound = |head: &str, body: String| -> Vec<String> {
            let claims = claims(&format!("{head}class P {{\n{body}}}\n"));
            claims
                .iter()
                .map(|claim| claim[claim.len() - 4..].to_owned())
                .collect()
        };
        for off in [
            "false",
            "!true",
            "(false)",
            "X && false",
            "!(true)",
            "false || !true",
        ] {
            let body = format!("#if {off} // why\n{a}#else\n{b}#endif\n");
            assert_eq!(bound("", body), ["FR-2"], "{off}");
        }
        for on in ["true", "!false", "X || true"] {
            let body = format!("  # if {on}\n{a}#elif Y\n{b}#else\n{c}#endif\n");
            assert_eq!(bound("", body), ["FR-1"], "{on}");
        }
        for open in ["X", "!X", "!(false || X)", "X == true", "X && true"] {
            let body = format!("#if {open}\n{a}#else\n{b}#endif\n");
            assert_eq!(bound("", body), ["FR-1", "FR-2"], "{open}");
        }
        let set = format!("#if X\n{a}#else\n{b}#endif\n");
        assert_eq!(bound("#define X\n", set.clone()), ["FR-1"]);
        assert_eq!(bound("#undef X\n", set.clone()), ["FR-2"]);
        assert_eq!(bound("#if Y\n#undef X\n#endif\n", set), ["FR-1", "FR-2"]);
        // Disabled text is no code, and an inner directive still counts.
        let prose = format!("#if false\nDon't \" /* {a}#if X\n{b}#endif\n{b}#endif\n{c}");
        assert_eq!(bound("", prose), ["FR-3"]);
        // A line of a string or a comment is no directive.
        let text = format!("string s = @\"\n#if false\n\"; /*\n#if false\n*/ string t = \"\"\"\n#if false\n\"\"\";\n{a}");
        assert_eq!(bound("", text), ["FR-1"]);
    }

    #[trace("FR-051-AC-96")]
    #[test]
    fn a_hole_of_an_interpolated_string_hides_no_directive() {
        let dead = "#if false\n[Implements(\"FR-1\")] void Dead() { }\n#else\n[Implements(\"FR-2\")] void Live() { }\n#endif\n";
        for text in [
            r#"$"{string.Join("/*", a)}""#,
            r#"$"{{ {F("/*.txt")} }} \" {a["/*"]:0.0}""#,
            r#"$"{$"{F("/*")}"}" + $"{global::N.F("/*")}""#,
            r#"$@"c:\{F("/*")}"" /*""#,
            r#"@$"{F(@"/*")} {'"'}""#,
            r#"$""" "{F("/*")}" """"#,
            r#"$$""" { "/*" } {{F("/*")}} """"#,
            "$\"{F( // )\n\"/*\")}\"",
        ] {
            let source = format!("class P\n{{\n    string s = {text};\n{dead}}}\n");
            assert_eq!(claims(&source), ["I P.Live FR-2"], "{text}");
        }
    }

    #[trace("FR-051-AC-96")]
    #[test]
    fn branches_that_do_not_form_one_text_are_read_up_to_the_first_and_reported() {
        let warnings = |source: &str| -> Vec<String> {
            let extraction = read(source);
            assert_eq!(extraction.unread_sources(), []);
            extraction
                .diagnostics
                .into_iter()
                .map(|d| d.reason)
                .collect()
        };
        let parted = "class P {\n[Implements(\"FR-1\")]\n#if X\nvoid M(int a)\n#else\nvoid M(byte a)\n#endif\n{ }\n}\n";
        assert_eq!(claims(parted), ["I P.M FR-1"]);
        assert_eq!(warnings(parted), ["unread-branch: src/P.cs:5 #else"]);
        // The mark stands on `M` in one build, and never on `N`.
        let moved = "class P {\n#if X\n[Implements(\"FR-1\")]\n#else\nvoid N() { }\n#endif\nvoid M() { }\n}\n";
        assert_eq!(claims(moved), ["I P.M FR-1"]);
        assert_eq!(warnings(moved), ["unread-branch: src/P.cs:4 #else"]);
        // Here the mark stands on `M` or on `N`, by the build.
        let shared = "class P {\n[Implements(\"FR-1\")]\n#if X\nvoid M() { }\n#else\nvoid N() { }\n#endif\n}\n";
        assert_eq!(claims(shared), ["I P.M FR-1"]);
        assert_eq!(warnings(shared), ["unread-branch: src/P.cs:5 #else"]);
        // Each branch gives the same declaration a mark of its own.
        let marks = "class P {\n#if X\n[Implements(\"FR-1\")]\n#else\n[Implements(\"FR-2\")]\n#endif\nvoid M() { }\n}\n";
        assert_eq!(claims(marks), ["I P.M FR-1", "I P.M FR-2"]);
        assert_eq!(warnings(marks), [""; 0]);
    }

    #[trace("FR-051-AC-97", "FR-051-AC-81")]
    #[test]
    fn a_file_that_is_not_read_whole_yields_nothing_and_is_unread() {
        for broken in [
            "class P { [Implements(\"FR-1\")] void M() { } void N() { int x = ; } }\n",
            "class P { [Implements(\"FR-1\")] void M() { }\n",
            "class P { [Implements(\"FR-1\")] void M() { } }\n#if X\n",
            "class P { [Implements(\"FR-1\")] void M() { } }\n#endif\n",
            "class P { }\n#if X\n#else\n#elif Y\n#endif\n",
            "class P { }\n#else\n",
        ] {
            assert_eq!(unread(broken), 1, "{broken}");
        }
    }

    #[trace("FR-051-AC-75")]
    #[test]
    fn a_deep_or_long_file_is_read_on_a_small_stack_in_linear_time() {
        let deep = |n: usize| {
            format!(
                "class P {{ {}[Fact, Trace(\"FR-1\")] void M() {{ {}{} }}\n{}}}\n",
                "\n#if X\n".repeat(n),
                "{".repeat(n),
                "}".repeat(n),
                "\n#endif\n".repeat(n)
            )
        };
        let long = |n: usize| {
            let member = "#if X\n[Implements(\"FR-1\")]\n#else\n[Implements(\"FR-2\")]\n#endif\nvoid M() { }\n";
            format!("class P {{\n{}}}\n", member.repeat(n))
        };
        let time = move |source: String, count: usize| {
            let start = Instant::now();
            let extraction = read(&source);
            assert_eq!(extraction.symbols.len(), count);
            start.elapsed()
        };
        let run = move || {
            for (small, large) in [
                (time(deep(1_000), 2), time(deep(20_000), 2)),
                (time(long(200), 201), time(long(4_000), 4_001)),
            ] {
                let floor = Duration::from_millis(20);
                assert!(large < small.max(floor) * 100, "{small:?} {large:?}");
            }
        };
        std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(run)
            .unwrap()
            .join()
            .unwrap();
    }
}
