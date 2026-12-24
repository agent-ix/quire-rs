//! Java symbols, and the files that are not read (FR-051-AC-100, FR-051-AC-102).

use std::time::{Duration, Instant};

use ix_trace_rs::trace;
use quire_rs::symbols::{extract_file, SymbolExtraction, SymbolKind};
use quire_rs::traceability::SourceLanguage;

fn read(source: &str) -> SymbolExtraction {
    extract_file("src/P.java", SourceLanguage::Java, source)
}

/// The tests of a source, each with a `-` when it is ignored.
fn tests(source: &str) -> Vec<String> {
    let extraction = read(source);
    assert_eq!(extraction.unread_sources(), [], "{source}");
    let tests = extraction.symbols.into_iter();
    tests
        .filter(|symbol| symbol.kind == SymbolKind::TestFunction)
        .map(|test| {
            format!(
                "{}{}",
                if test.ignored { "-" } else { "" },
                test.qualified_name
            )
        })
        .collect()
}

#[trace("FR-051-AC-100")]
#[test]
fn each_declaration_is_a_symbol_under_the_names_around_it() {
    let source = r#"/* head */
package plant . core;
import java.util.List;
@interface Rated { int value() default 1; }
interface Startable { void start(); }
enum Mode { OFF { void next() { } }, ON; void next() { } }
record Reading(int level) { Reading { check(); } }
public sealed class Pump<T> implements Startable permits Big {
    private int level;
    Pump(int level) { this.level = level; }
    @Override
    // why
    public <U> void start() {
        class Local { void run() { } }
        Runnable r = new Runnable() { public void go() { } };
    }
    static class Seal { }
}
"#;
    let extraction = read(source);
    assert_eq!(extraction.unread_sources(), []);
    let symbols = extraction.symbols.iter();
    let found: Vec<_> = symbols
        .map(|s| {
            let is_type = s.kind == SymbolKind::Container;
            let kind = if is_type { "type" } else { "code" };
            (kind, s.qualified_name.as_str(), s.line)
        })
        .collect();
    assert_eq!(
        found,
        [
            ("type", "plant.core.Rated", 4),
            ("type", "plant.core.Startable", 5),
            ("code", "plant.core.Startable.start", 5),
            ("type", "plant.core.Mode", 6),
            ("code", "plant.core.Mode.next", 6),
            ("code", "plant.core.Mode.next", 6),
            ("type", "plant.core.Reading", 7),
            ("code", "plant.core.Reading.Reading", 7),
            ("type", "plant.core.Pump", 8),
            ("code", "plant.core.Pump.Pump", 10),
            ("code", "plant.core.Pump.start", 13),
            ("type", "plant.core.Pump.start.Local", 14),
            ("code", "plant.core.Pump.start.Local.run", 14),
            ("code", "plant.core.Pump.start.go", 15),
            ("type", "plant.core.Pump.Seal", 17),
        ]
    );
    let container = |name: &str| {
        let mut symbols = extraction.symbols.iter();
        let symbol = symbols.find(|s| s.qualified_name == name).unwrap();
        symbol.container.clone()
    };
    assert_eq!(container("plant.core.Pump"), None);
    assert_eq!(
        container("plant.core.Pump.Seal").as_deref(),
        Some("plant.core.Pump")
    );
}

#[trace("FR-051-AC-100", "FR-051-AC-27")]
#[test]
fn only_a_test_annotation_of_a_runner_makes_a_test() {
    for mark in [
        "@Test",
        "@org.junit.Test",
        "@org.junit.jupiter.api.Test",
        "@Test(timeout = 5)",
        "@ParameterizedTest(name = \"{0}\")",
        "@RepeatedTest(3)",
        "@TestFactory",
        "@TestTemplate",
        "public @Test",
    ] {
        let source = format!("class P {{\n{mark} void t() {{ }}\n}}\n");
        assert_eq!(tests(&source), ["P.t"], "{mark}");
    }
    for other in [
        "@Tests",
        "@BeforeEach",
        "@Trace(\"FR-1\")",
        "@Test.None",
        "@Tag(\"Test\")",
    ] {
        let source = format!("class P {{\n{other} void t() {{ }}\n}}\n");
        assert_eq!(tests(&source), [""; 0], "{other}");
    }
    // No runner looks for tests in these places.
    for hidden in [
        "class P { void m() { class L { @Test void t() { } } } }\n",
        "class P { Object o = new Object() { @Test public void t() { } }; }\n",
        "enum P { A { @Test public void t() { } } }\n",
        "class P { @Test P() { } }\n",
    ] {
        assert_eq!(tests(hidden), [""; 0], "{hidden}");
    }
    for ignored in [
        "class P { @Test @Disabled void t() { } }\n",
        "class P { @Test(enabled = false) void t() { } }\n",
        "@Ignore(\"why\") class P { @Test void t() { } }\n",
        "@Test(enabled = false) class P { public void t() { } }\n",
    ] {
        assert_eq!(tests(ignored), ["-P.t"], "{ignored}");
    }
    let nested = "class P { @Nested class In { @Test void t() { } } }\n";
    assert_eq!(tests(nested), ["P.In.t"]);
}

#[trace("FR-051-AC-100")]
#[test]
fn a_test_annotation_on_a_class_covers_its_public_methods() {
    let source = "@Test public class P {\n public void a() { }\n void b() { }\n public static void c() { }\n public int d() { return 1; }\n @BeforeMethod public void e() { }\n @DataProvider public void f() { }\n public P() { }\n static class In { public void g() { } }\n Object o = new Object() { public void h() { } };\n}\n";
    assert_eq!(tests(source), ["P.a"]);
    let own = "@Test(enabled = false) class P {\n @Test void a() { }\n public void b() { }\n}\n";
    assert_eq!(tests(own), ["P.a", "-P.b"]);
}

#[trace("FR-051-AC-102", "FR-051-AC-81")]
#[test]
fn a_file_with_a_syntax_error_yields_nothing_and_is_unread() {
    for broken in [
        // The missing brace hides `u` in the body of `t`.
        "class P {\n@Test void t() { if (x) { }\n@Test void u() { }\n}\n",
        "class P { @Test void t() { int x = ; } }\n",
        "class P { @Test void t( { } }\n",
        "class P { P() { check(); super(1); } }\n",
        "class P { void m() { enum E { A, , B } } }\n",
    ] {
        let extraction = read(broken);
        assert_eq!(extraction.symbols, [], "{broken}");
        assert_eq!(extraction.unread_sources().len(), 1, "{broken}");
    }
}

#[trace("FR-051-AC-102")]
#[test]
fn a_module_import_is_read_as_a_blank_line() {
    let source = "package a;\nimport module java.base;\n  import  module  java.sql ; import java.util.List;\nclass P { @Test void t() { } }\n";
    assert_eq!(tests(source), ["a.P.t"]);
    let symbols = read(source).symbols;
    assert_eq!(symbols.last().unwrap().line, 4);
    // A package can have the name.
    assert_eq!(
        tests("import module.Foo;\nclass P { @Test void t() { } }\n"),
        ["P.t"]
    );
}

#[trace("FR-051-AC-75")]
#[test]
fn a_deep_or_long_file_is_read_on_a_small_stack_in_linear_time() {
    let blocks = |n: usize| {
        let (open, close) = ("{".repeat(n), "}".repeat(n));
        format!("class P {{ @Test void t() {{ {open}{close} }} }}\n")
    };
    let sum = |n: usize| {
        let sum = "+ \"a\"".repeat(n);
        format!("class P {{ @Test @Trace(\"FR-1\"{sum}) void t() {{ }} }}\n")
    };
    let members = |n: usize| {
        let member = "@Test @Trace(\"FR-1\") /* c */ public void t() { }\n";
        format!("@Test class P {{\n{}}}\n", member.repeat(n))
    };
    let marks = |n: usize| {
        let marks = "@Trace(\"FR-1\")\n".repeat(n);
        format!("class P {{\n@Test {marks} void t() {{ }}\n}}\n")
    };
    let time = |source: String, count: usize| {
        let start = Instant::now();
        let extraction = read(&source);
        assert_eq!(extraction.symbols.len(), count);
        start.elapsed()
    };
    let run = move || {
        for (name, small, large) in [
            ("blocks", time(blocks(1_000), 2), time(blocks(20_000), 2)),
            ("sum", time(sum(1_000), 2), time(sum(20_000), 2)),
            (
                "members",
                time(members(200), 201),
                time(members(4_000), 4_001),
            ),
            ("marks", time(marks(1_000), 2), time(marks(20_000), 2)),
        ] {
            let floor = Duration::from_millis(20);
            assert!(
                large < small.max(floor) * 100,
                "{name}: {small:?} {large:?}"
            );
        }
    };
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}
