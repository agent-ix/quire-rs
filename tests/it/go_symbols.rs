//! Go symbols, tests and the files that are not read (FR-051-AC-105, AC-106, AC-110,
//! AC-111).

use std::path::Path;
use std::time::{Duration, Instant};

use ix_trace_rs::trace;
use quire_rs::symbols::{extract_file, extract_tree, SymbolExtraction, SymbolKind};
use quire_rs::traceability::SourceLanguage;

fn read_as(path: &str, source: &str) -> SymbolExtraction {
    extract_file(path, SourceLanguage::Go, source)
}

fn read(source: &str) -> SymbolExtraction {
    read_as("plant/pump.go", source)
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[trace("FR-051-AC-105")]
#[test]
fn each_declaration_of_the_package_is_a_symbol() {
    let source = r#"package plant

import "fmt"

// Pump moves water.
type Pump struct{ level int }

type (
	Mode  int
	Alias = Pump
	Stack[T any] struct{ items []T }
	// Starter starts.
	Starter interface{ Start() error }
)

type Func func(a, b int) (int, error)

const Limit = 4

var handler = func() { type Hidden struct{} }

func Start() { type Local struct{}; f := func() {}; f() }

func Map[K comparable, V any](m map[K]V) {}

func (p *Pump) Start() {}
func (p Pump) Stop() {}
func (Pump) Name() string { return fmt.Sprint(1) }
func (s *Stack[T]) Push(item T) {}
func (Table[K, _]) Get() {}
func (_ Stack[_]) Len() int { return 0 }
func ((*Pump)) Odd() {}
func _() {}
func (p Pump) _() {}

type _ struct{}
type _ = Pump
"#;
    let extraction = read(source);
    assert_eq!(extraction.diagnostics, []);
    let symbols = extraction.symbols.iter();
    let found: Vec<_> = symbols
        .map(|s| {
            let is_type = s.kind == SymbolKind::Container;
            let kind = if is_type { "type" } else { "code" };
            (
                kind,
                s.qualified_name.as_str(),
                s.container.as_deref(),
                s.line,
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("type", "Pump", None, 6),
            ("type", "Mode", None, 9),
            ("type", "Alias", None, 10),
            ("type", "Stack", None, 11),
            ("type", "Starter", None, 13),
            ("type", "Func", None, 16),
            ("code", "Start", None, 22),
            ("code", "Map", None, 24),
            ("code", "Pump.Start", Some("Pump"), 26),
            ("code", "Pump.Stop", Some("Pump"), 27),
            ("code", "Pump.Name", Some("Pump"), 28),
            ("code", "Stack.Push", Some("Stack"), 29),
            // Another file declares the type.
            ("code", "Table.Get", None, 30),
            ("code", "Stack.Len", Some("Stack"), 31),
            ("code", "Pump.Odd", Some("Pump"), 32),
        ]
    );
    let pump = &extraction.symbols[0];
    assert_eq!((pump.leading_line, pump.end_line), (5, 6));
    let starter = &extraction.symbols[4];
    assert_eq!((starter.leading_line, starter.end_line), (12, 13));
}

#[trace("FR-051-AC-105", "FR-051-AC-31")]
#[test]
fn several_init_functions_share_an_id_without_a_warning() {
    let extraction = read("package p\n\nfunc init() {}\n\nfunc init() {}\n");
    assert_eq!(extraction.symbols.len(), 2);
    assert_eq!(extraction.symbols[0].id, extraction.symbols[1].id);
    assert_eq!(extraction.diagnostics, []);
    // The control: another name that repeats is still reported.
    let repeated = read("package p\n\nfunc start() {}\n\nfunc start() {}\n");
    assert_eq!(repeated.diagnostics.len(), 1);
    assert!(repeated.diagnostics[0]
        .reason
        .starts_with("symbol-id-collision"));
}

#[trace("FR-051-AC-106")]
#[test]
fn a_test_is_what_the_go_command_runs_as_one() {
    use SymbolKind::{Benchmark, Function, FuzzTarget, TestFunction};
    for (declaration, kind) in [
        ("func TestPump(t *testing.T) {}", TestFunction),
        ("func Test(t *testing.T) {}", TestFunction),
        ("func Test_pump(t *testing.T) {}", TestFunction),
        ("func Test1(t *testing.T) {}", TestFunction),
        ("func TestÉtat(t *testing.T) {}", TestFunction),
        ("func Testª(t *testing.T) {}", TestFunction),
        ("func TestPump(*testing.T) {}", TestFunction),
        ("func TestPump(t *T) {}", TestFunction),
        ("func TestPump(tt *check.T,) {}", TestFunction),
        (
            "func TestPump(/* the test */ t *testing.T) () {}",
            TestFunction,
        ),
        ("func TestMain(t *testing.T) {}", TestFunction),
        ("func BenchmarkPump(b *testing.B) {}", Benchmark),
        ("func Benchmark(b *testing.B) {}", Benchmark),
        ("func FuzzPump(f *testing.F) {}", FuzzTarget),
        ("func Testpump(t *testing.T) {}", Function),
        ("func Testé(t *testing.T) {}", Function),
        ("func Benchmarks(b *testing.B) {}", Function),
        ("func testPump(t *testing.T) {}", Function),
        ("func MyTest(t *testing.T) {}", Function),
        ("func TestMain(m *testing.M) {}", Function),
        ("func TestPump(b *testing.B) {}", Function),
        ("func FuzzPump(t *testing.T) {}", Function),
        ("func TestPump(t testing.T) {}", Function),
        ("func TestPump(t testing.TB) {}", Function),
        ("func TestPump(t **testing.T) {}", Function),
        ("func TestPump(t *(testing.T)) {}", Function),
        ("func TestPump(t ...*testing.T) {}", Function),
        ("func TestPump(t, u *testing.T) {}", Function),
        ("func TestPump(t *testing.T, n int) {}", Function),
        ("func TestPump() {}", Function),
        ("func TestPump(t *testing.T) error { return nil }", Function),
        (
            "func TestPump(t *testing.T) (err error) { return }",
            Function,
        ),
        ("func TestPump[T any](t *testing.T) {}", Function),
        ("func (s *Suite) TestPump(t *testing.T) {}", Function),
        ("func (s *Suite) TestPump() {}", Function),
        ("func ExamplePump() {}", Function),
    ] {
        let source = format!("package plant\n\n{declaration}\n");
        let extraction = read_as("plant/pump_test.go", &source);
        assert_eq!(extraction.symbols.len(), 1, "{declaration}");
        assert_eq!(extraction.symbols[0].kind, kind, "{declaration}");
        for path in ["plant/pump.go", "plant/pumptest.go", "plant/test.go"] {
            let other = read_as(path, &source);
            assert_eq!(other.symbols[0].kind, Function, "{path}: {declaration}");
        }
    }
}

#[trace("FR-051-AC-110")]
#[test]
fn a_go_file_that_the_go_command_ignores_is_counted_and_not_read() {
    let root = tempfile::tempdir().unwrap();
    // The walk skips hidden names, and that of a temporary folder can be one.
    let tree = root.path().join("vendor/_tree");
    let go = "package plant\n\nfunc Start() {}\n";
    for path in [
        "vendor/a/a.go",
        "x/vendor/a.go",
        "x/testdata/a.go",
        "_old/a.go",
        "x/_a.go",
    ] {
        write(&tree, path, go);
    }
    for path in ["vendored/a.go", "x/vendor.go", "x/a_.go", "x/testdata.go"] {
        write(&tree, path, go);
    }
    // Another language is read there, also beside the Go files.
    write(&tree, "vendor/a/a.py", "def start(): pass\n");
    write(&tree, "x/testdata/a.py", "def start(): pass\n");
    let generated =
        "// Code generated by stringer. DO NOT EDIT.\n\npackage plant\n\nfunc Name() {}\n";
    write(&tree, "x/generated.go", generated);
    let constrained = "//go:build ignore || (linux && !cgo)\n\npackage plant\n\nfunc Run() {}\n";
    write(&tree, "x/run_windows.go", constrained);
    let extraction = extract_tree(&tree);
    assert_eq!(extraction.excluded_source_files, 5);
    assert_eq!(extraction.diagnostics, []);
    let files: Vec<&str> = extraction.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        files,
        [
            "vendor/a/a.py",
            "vendored/a.go",
            "x/a_.go",
            "x/generated.go",
            "x/run_windows.go",
            "x/testdata.go",
            "x/testdata/a.py",
            "x/vendor.go",
        ]
    );
    let names = |path: &str| -> Vec<&str> {
        let symbols = extraction.symbols.iter().filter(|s| s.path == path);
        symbols.map(|s| s.qualified_name.as_str()).collect()
    };
    assert_eq!(names("x/generated.go"), ["Name"]);
    assert_eq!(names("x/run_windows.go"), ["Run"]);
}

#[trace("FR-051-AC-111", "FR-051-AC-81")]
#[test]
fn a_file_with_a_syntax_error_yields_nothing_and_the_others_are_read() {
    for (broken, line) in [
        // The missing brace hides `Second` in the body of `First`.
        (
            "func (r R) First() {\n\tif x {\n}\n\nfunc (r R) Second() {}\n\nfunc Third() {}\n",
            None,
        ),
        ("func F() {\n\tx := 1 +\n}\n", None),
        ("func F( {\n}\n", Some(3)),
        ("type T struct {\n", None),
        ("var s = \"open\n", Some(3)),
    ] {
        let source = format!("package plant\n\n{broken}");
        let extraction = read(&source);
        assert_eq!(extraction.symbols, [], "{broken}");
        assert_eq!(extraction.unread_sources().len(), 1, "{broken}");
        assert_eq!(extraction.diagnostics.len(), 1, "{broken}");
        let reason = &extraction.diagnostics[0].reason;
        assert!(reason.contains("syntax error"), "{reason}");
        if let Some(line) = line {
            assert!(reason.starts_with(&format!("line {line}:")), "{reason}");
        }
    }
    let root = tempfile::tempdir().unwrap();
    let tree = root.path().join("tree");
    write(&tree, "a.go", "package plant\n\nfunc F( {\n");
    write(&tree, "b.go", "package plant\n\nfunc G() {}\n");
    let extraction = extract_tree(&tree);
    assert_eq!(extraction.symbols.len(), 1);
    let unread = extraction.unread_sources();
    let unread: Vec<&str> = unread.iter().map(|u| u.path.as_str()).collect();
    assert_eq!(unread, ["a.go"]);
}

#[trace("FR-051-AC-111")]
// tree-sitter-go 0.25.0 is older than these forms. When a new grammar reads one, this
// test fails and the criterion loses the sentence about it.
#[test]
fn a_file_with_go_that_the_grammar_does_not_know_is_unread() {
    for newer in [
        "func F() { p := new(\"a\"); _ = p }\n",
        "func F() { p := new(x + 1); _ = p }\n",
        "func (r *R) Map[T any](x T) T { return x }\n",
    ] {
        let extraction = read(&format!("package plant\n\n{newer}\nfunc G() {{}}\n"));
        assert_eq!(extraction.symbols, [], "{newer}");
        assert_eq!(extraction.unread_sources().len(), 1, "{newer}");
    }
    // The controls: the older forms of both, and the call of a generic method.
    for known in [
        "func F() { p := new(int); _ = p }\n",
        "func Map[T any](r *R, x T) T { return x }\n",
        "func F(r *R) { r.Map[int](1) }\n",
    ] {
        let extraction = read(&format!("package plant\n\n{known}\nfunc G() {{}}\n"));
        assert_eq!(extraction.symbols.len(), 2, "{known}");
    }
}

#[trace("FR-051-AC-75")]
#[test]
fn a_deep_or_long_file_is_read_on_a_small_stack_in_linear_time() {
    fn test(body: String) -> String {
        format!("package p\n\nfunc TestP(t *testing.T) {{\n{body}\n}}\n\nfunc After() {{}}\n")
    }
    let blocks = |n: usize| test(format!("{}{}", "{\n".repeat(n), "}\n".repeat(n)));
    let closures = |n: usize| {
        let open = "t.Run(\"a\", func(t *testing.T) {\n".repeat(n);
        test(format!("{open}{}", "})\n".repeat(n)))
    };
    let calls = |n: usize| test("ix.V(t, \"FR-1\", tc.id)\nix.V(t, \"FR-1\")\n".repeat(n));
    let ids = |n: usize| test(format!("ix.V(t{})", ", \"FR-1\"".repeat(n)));
    let comments = |n: usize| {
        let lines = "//ix:implements FR-1\n".repeat(n);
        format!("package p\n\n{lines}func A() {{}}\n\nfunc B() {{}}\n")
    };
    let types = |n: usize| {
        let types: String = (0..n).map(|at| format!("\t// c\n\tT{at} int\n")).collect();
        format!("package p\n\ntype (\n{types})\n")
    };
    let time = |source: String, count: usize| {
        let start = Instant::now();
        let extraction = read_as("p_test.go", &source);
        assert_eq!(extraction.symbols.len(), count);
        start.elapsed()
    };
    let run = move || {
        for (name, small, large) in [
            ("blocks", time(blocks(1_000), 2), time(blocks(20_000), 2)),
            (
                "closures",
                time(closures(500), 2),
                time(closures(10_000), 2),
            ),
            ("calls", time(calls(1_000), 2), time(calls(20_000), 2)),
            ("ids", time(ids(1_000), 2), time(ids(20_000), 2)),
            (
                "comments",
                time(comments(1_000), 2),
                time(comments(20_000), 2),
            ),
            ("types", time(types(200), 200), time(types(4_000), 4_000)),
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
