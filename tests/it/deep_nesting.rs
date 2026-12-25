//! Source nested far deeper than the call stack allows (FR-051-AC-75).
//!
//! A stack overflow aborts the process, so every test runs in a child process, on
//! a thread with the 2 MiB stack that worker threads and foreign callers have.

use ix_trace_rs::trace;
use proptest::prelude::*;
use quire_rs::symbols::{extract_tree, DiagnosticSeverity, Symbol, SymbolExtraction};
use std::process::Command;

const LEVELS: usize = 20_000;
const CHILD: &str = "QUIRE_DEEP_NESTING_CHILD";

/// Runs `body` in a child process that executes only the test `name`.
fn in_child(name: &str, body: fn()) {
    let test = format!("deep_nesting::{name}");
    if std::env::var(CHILD).is_ok_and(|child| child == test) {
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(body)
            .expect("a thread starts")
            .join()
            .expect("the body passes");
        return;
    }
    let output = Command::new(std::env::current_exe().expect("test binary"))
        .args(["--exact", &test, "--nocapture"])
        .env(CHILD, &test)
        .output()
        .expect("the child starts");
    let text = [output.stdout, output.stderr].concat();
    let text = String::from_utf8_lossy(&text);
    let tail = text.len().saturating_sub(2000);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{}: {}",
        output.status,
        text.get(tail..).unwrap_or(&text)
    );
}

/// One nested form: `head`, `open` once per level, `middle`, `close` once per
/// level, `tail`.
struct Form {
    file: &'static str,
    head: &'static str,
    open: &'static str,
    middle: &'static str,
    close: &'static str,
    tail: &'static str,
}

impl Form {
    fn text(&self, levels: usize) -> String {
        let (open, close) = (self.open.repeat(levels), self.close.repeat(levels));
        [self.head, &open, self.middle, &close, self.tail].concat()
    }

    /// Where a line of the text with three levels stands in the text with `levels`.
    fn moved(&self, line: usize, levels: usize) -> usize {
        let lines = |text: &str| text.matches('\n').count();
        let (open, close) = (lines(self.open), lines(self.close));
        let below = lines(self.head) + 3 * open;
        let has_open_line = !self.middle.is_empty() && !self.middle.ends_with('\n');
        let closing = below + lines(self.middle) + usize::from(has_open_line);
        match line - 1 {
            line if line < below => line + 1,
            line if line < closing => line + 1 + (levels - 3) * open,
            // The end of an outer declaration comes after all lines that close a level.
            line => line + 1 + (levels - 3) * (open + close),
        }
    }
}

const fn form(
    file: &'static str,
    head: &'static str,
    open: &'static str,
    middle: &'static str,
    close: &'static str,
    tail: &'static str,
) -> Form {
    Form {
        file,
        head,
        open,
        middle,
        close,
        tail,
    }
}

/// A small file per adapter of this build, with the symbol `healthy`.
const HEALTHY: &[(&str, &str)] = &[
    #[cfg(feature = "c-symbols")]
    ("neighbour.c", "int healthy(void) { return 1; }\n"),
    #[cfg(feature = "cpp-symbols")]
    ("neighbour.cpp", "int healthy() { return 1; }\n"),
    #[cfg(feature = "rust-symbols")]
    ("neighbour.rs", "fn healthy() {}\n"),
    #[cfg(feature = "typescript-symbols")]
    ("neighbour.ts", "function healthy() {}\n"),
    #[cfg(feature = "python-symbols")]
    ("neighbour.py", "def healthy():\n    pass\n"),
    #[cfg(feature = "shell-symbols")]
    ("neighbour.sh", "healthy() { true; }\n"),
];

/// The extraction of a tree that holds `files` beside the healthy ones, which must
/// all give their symbol.
fn extract_with<'a>(files: impl IntoIterator<Item = (&'a str, String)>) -> SymbolExtraction {
    let root = tempfile::tempdir().expect("a directory");
    for (name, text) in HEALTHY {
        std::fs::write(root.path().join(name), text).expect("a healthy file");
    }
    for (name, text) in files {
        std::fs::write(root.path().join(name), text).expect("a deep file");
    }
    let extraction = extract_tree(root.path());
    for (name, _) in HEALTHY {
        assert_eq!(
            names(&extraction, name)
                .iter()
                .filter(|n| *n == "healthy")
                .count(),
            1,
            "{name} lost its symbol"
        );
    }
    extraction
}

fn names(extraction: &SymbolExtraction, file: &str) -> Vec<String> {
    extraction
        .symbols
        .iter()
        .filter(|symbol| symbol.path == file)
        .map(|symbol| symbol.qualified_name.clone())
        .collect()
}

fn errors<'a>(extraction: &'a SymbolExtraction, file: &str) -> Vec<&'a str> {
    extraction
        .diagnostics
        .iter()
        .filter(|found| found.path == file && found.severity == DiagnosticSeverity::Error)
        .map(|found| found.reason.as_str())
        .collect()
}

/// The symbols of `file`, each with its lines changed by `moved`.
fn symbols(
    extraction: &SymbolExtraction,
    file: &str,
    moved: impl Fn(usize) -> usize,
) -> Vec<Symbol> {
    let symbols = extraction.symbols.iter().filter(|found| found.path == file);
    let symbols = symbols.map(|found| {
        let mut symbol = found.clone();
        let attributes = symbol.attributes.iter_mut();
        let own = [
            &mut symbol.line,
            &mut symbol.leading_line,
            &mut symbol.end_line,
        ];
        let lines = attributes
            .chain(&mut symbol.tag_comments)
            .chain(&mut symbol.body_calls)
            .map(|attribute| &mut attribute.line);
        lines.chain(own).for_each(|line| *line = moved(*line));
        symbol
    });
    symbols.collect()
}

/// Every form gives the symbols it gives at three levels, and no error: the same
/// kind, name, container, ignore mark and comments, and the line it has now.
fn reads_like_a_shallow_file(forms: &[Form]) {
    for form in forms {
        let shallow = extract_with([(form.file, form.text(3))]);
        let deep = extract_with([(form.file, form.text(LEVELS))]);
        let mut expected = symbols(&shallow, form.file, |line| form.moved(line, LEVELS));
        let mut found = symbols(&deep, form.file, |line| line);
        let label = format!("{} {:?} {:?}", form.file, form.open, form.middle);
        let is_named = |symbol: &Symbol| {
            let name = &symbol.qualified_name;
            name == "after" || name.contains("below")
        };
        assert!(expected.iter().any(is_named), "{label}");
        assert_eq!(errors(&deep, form.file), [""; 0], "{label}");
        if form.middle.contains("() => 1") {
            // The attributes of a wrapped function are the calls that wrap it.
            for symbol in expected.iter_mut().chain(&mut found) {
                symbol.attributes.clear();
            }
        }
        if form.open == "f()(" {
            // Each `f()` in the body of a test is a call that could be a marker.
            for symbol in expected.iter_mut().chain(&mut found) {
                symbol.body_calls.clear();
            }
        }
        if form.open == "/*" {
            // The comment above the declaration is as long as it is deep.
            for symbol in expected.iter_mut().chain(&mut found) {
                symbol.tag_comments.clear();
            }
        }
        assert_eq!(found, expected, "{label}");
    }
}

/// Every form gives one error that names the file, and no symbol.
fn is_reported(forms: &[Form], levels: usize, reason: &str) {
    for form in forms {
        let deep = extract_with([(form.file, form.text(levels))]);
        let label = format!("{} {:?}", form.file, form.open);
        let found = errors(&deep, form.file);
        assert!(
            matches!(found.as_slice(), [one] if one.contains(reason)),
            "{label}: {found:?}"
        );
        assert_eq!(names(&deep, form.file), [""; 0], "{label}");
    }
}

#[cfg(feature = "c-symbols")]
const C_TAIL: &str = "\nint after(void) { return 1; }\n";

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn c_source_nested_deeper_than_the_stack_is_read() {
    in_child("c_source_nested_deeper_than_the_stack_is_read", || {
        const BODY_TAIL: &str = "\nreturn a; }\nint after(void) { return 1; }\n";
        const EXPRESSION_TAIL: &str = "; }\nint after(void) { return 1; }\n";
        reads_like_a_shallow_file(&[
            form(
                "deep.c",
                "int f(int a) {\n",
                "if (a) { a--; } else ",
                "{ }",
                "",
                BODY_TAIL,
            ),
            form("deep.c", "int f(int a) {\n", "{\n", "", "}\n", BODY_TAIL),
            form(
                "deep.c",
                "int f(int a) { return ",
                "(",
                "a",
                ")",
                EXPRESSION_TAIL,
            ),
            form(
                "deep.c",
                "int f(int a) { return a",
                " + a",
                "",
                "",
                EXPRESSION_TAIL,
            ),
            form(
                "deep.c",
                "int a[] = ",
                "{",
                "1",
                "}",
                ";\nint after(void) { return 1; }\n",
            ),
            form("deep.c", "", "struct { ", "int x;", " } y;", C_TAIL),
            form("deep.c", "", "#if A\n", "int x;\n", "#endif\n", C_TAIL),
            // The declarator of the definition itself.
            form(
                "deep.c",
                "int ",
                "(*",
                "f(int a)",
                ")(void)",
                " { return 0; }\nint after(void) { return 1; }\n",
            ),
        ]);
    });
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn cpp_source_nested_deeper_than_the_stack_is_read() {
    in_child("cpp_source_nested_deeper_than_the_stack_is_read", || {
        const TAIL: &str = "\nint after() { return 1; }\n";
        const BODY_TAIL: &str = "\nreturn 0; }\nint after() { return 1; }\n";
        reads_like_a_shallow_file(&[
            form(
                "deep.cpp",
                "int f(int a) {\n",
                "if (a) { a--; } else ",
                "{ }",
                "",
                BODY_TAIL,
            ),
            form(
                "deep.cpp",
                "int f(int a) {\n",
                "{\n",
                "a--;\n",
                "}\n",
                BODY_TAIL,
            ),
            form(
                "deep.cpp",
                "int f(int a) { a = ",
                "(",
                "a",
                ")",
                ";\nreturn 0; }\nint after() { return 1; }\n",
            ),
            form(
                "deep.cpp",
                "int f() { ",
                "auto l = [] { ",
                "",
                "}; ",
                BODY_TAIL,
            ),
            form(
                "deep.cpp",
                "",
                "namespace {\n",
                "int in() { return 0; }\n",
                "}\n",
                TAIL,
            ),
            form(
                "deep.cpp",
                "int f(int a) { a",
                " << a",
                "",
                "",
                ";\nreturn 0; }\nint after() { return 1; }\n",
            ),
            form(
                "deep.cpp",
                "struct S { operator ",
                "A<",
                "int",
                "> ",
                "(); };\nint after() { return 1; }\n",
            ),
        ]);
    });
}

#[cfg(feature = "rust-symbols")]
#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn rust_source_nested_deeper_than_the_stack_is_read() {
    in_child("rust_source_nested_deeper_than_the_stack_is_read", || {
        const TAIL: &str = "\nfn after() {}\n";
        const BODY_TAIL: &str = "\n}\nfn after() {}\n";
        reads_like_a_shallow_file(&[
            form(
                "deep.rs",
                "fn f(a: bool) {\n",
                "if a { } else ",
                "{ }",
                "",
                BODY_TAIL,
            ),
            form("deep.rs", "fn f() {\n", "{\n", "", "}\n", BODY_TAIL),
            form("deep.rs", "fn f() -> u8 { ", "(", "1", ")", BODY_TAIL),
            form("deep.rs", "fn f() -> u8 { 1", " + 1", "", "", BODY_TAIL),
            form(
                "deep.rs",
                "fn f() { a",
                ".b()",
                "",
                "",
                "; }\nfn after() {}\n",
            ),
            form(
                "deep.rs",
                "type T = ",
                "Vec<",
                "u8",
                ">",
                ";\nfn after() {}\n",
            ),
            form("deep.rs", "m! { ", "(", "", ")", BODY_TAIL),
            form("deep.rs", "proptest! { ", "(", "", ")", BODY_TAIL),
            form("deep.rs", "", "/*", "", "*/", TAIL),
        ]);
    });
}

#[cfg(feature = "typescript-symbols")]
#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn typescript_source_nested_deeper_than_the_stack_is_read() {
    in_child(
        "typescript_source_nested_deeper_than_the_stack_is_read",
        || {
            const TAIL: &str = ";\nfunction after() {}\n";
            const BODY_TAIL: &str = "\n}\nfunction after() {}\n";
            reads_like_a_shallow_file(&[
                form(
                    "deep.ts",
                    "function f(a: boolean) {\n",
                    "if (a) { } else ",
                    "{ }",
                    "",
                    BODY_TAIL,
                ),
                form("deep.ts", "function f() {\n", "{\n", "", "}\n", BODY_TAIL),
                form("deep.ts", "const x = ", "(", "1", ")", TAIL),
                form("deep.ts", "const x = ", "[", "1", "]", TAIL),
                form("deep.ts", "const x = 'a'", " + 'a'", "", "", TAIL),
                form("deep.ts", "const x = a", ".b(1)", "", "", TAIL),
                form("deep.ts", "const x = ", "a(1)(", "() => 1", ")", TAIL),
                form(
                    "deep.ts",
                    "it",
                    ".only",
                    "",
                    "",
                    "('t', () => {});\nfunction after() {}\n",
                ),
                form("deep.ts", "type T = ", "A<", "1", ">", TAIL),
                form("deep.tsx", "const x = ", "<a>", "", "</a>", TAIL),
                // The recovery of `abstract?:` looks for other errors in the file.
                form(
                    "deep.ts",
                    "function f() {\n",
                    "{\n",
                    "interface A { abstract?: boolean; }\n",
                    "}\n",
                    BODY_TAIL,
                ),
            ]);
        },
    );
}

/// Curried arguments, each call the one argument of the call around it, are
/// read in time proportional to their number. A walk of the whole chain for
/// every call takes minutes at this depth, so the limit is far from both.
#[cfg(feature = "typescript-symbols")]
#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn typescript_curried_arguments_are_read_in_linear_time() {
    in_child(
        "typescript_curried_arguments_are_read_in_linear_time",
        || {
            let forms = [
                form(
                    "deep.ts",
                    "const x = ",
                    "f()(",
                    "1",
                    ")",
                    ";\nfunction after() {}\n",
                ),
                form(
                    "deep.ts",
                    "it('t', () => { ",
                    "f()(",
                    "1",
                    ")",
                    "; });\nfunction after() {}\n",
                ),
            ];
            let started = std::time::Instant::now();
            reads_like_a_shallow_file(&forms);
            let taken = started.elapsed();
            assert!(taken.as_secs() < 60, "{taken:?}");
        },
    );
}

#[cfg(feature = "python-symbols")]
#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn python_source_nested_deeper_than_the_stack_is_read() {
    in_child("python_source_nested_deeper_than_the_stack_is_read", || {
        const TAIL: &str = "\ndef after():\n    pass\n";
        reads_like_a_shallow_file(&[
            form("deep.py", "x = ", "(", "1", ")", TAIL),
            form("deep.py", "x = ", "[", "1", "]", TAIL),
            form("deep.py", "x = 1", " + 1", "", "", TAIL),
            form("deep.py", "x = a", ".b()", "", "", TAIL),
            form("deep.py", "x = ", "not ", "1", "", TAIL),
        ]);
    });
}

#[cfg(feature = "shell-symbols")]
#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn shell_source_nested_deeper_than_the_stack_is_read() {
    in_child("shell_source_nested_deeper_than_the_stack_is_read", || {
        const TAIL: &str = "\nafter() { true; }\n";
        reads_like_a_shallow_file(&[
            form("deep.sh", "", "( ", "true", " )", TAIL),
            form("deep.sh", "x=", "$(echo ", "1", ")", TAIL),
            form("deep.sh", "", "if true; then\n", "true\n", "fi\n", TAIL),
        ]);
    });
}

/// The grammar tells where the declaration structure fails, however deep.
#[trace("FR-051-AC-75", "FR-051-AC-9")]
#[test]
fn an_error_deeper_than_the_stack_is_reported_with_its_line() {
    in_child(
        "an_error_deeper_than_the_stack_is_reported_with_its_line",
        || {
            #[cfg(feature = "c-symbols")]
            is_reported(
                &[form(
                    "deep.c",
                    "",
                    "struct {\n",
                    "int = x;\n",
                    "} y;\n",
                    C_TAIL,
                )],
                LEVELS,
                "line 20001:",
            );
            #[cfg(feature = "rust-symbols")]
            is_reported(
                &[form(
                    "deep.rs",
                    "",
                    "mod m {\n",
                    "fn (\n",
                    "}\n",
                    "fn after() {}\n",
                )],
                LEVELS,
                "line 20001:",
            );
            // An error in a body is no error of the declaration structure.
            #[cfg(feature = "rust-symbols")]
            reads_like_a_shallow_file(&[form(
                "deep.rs",
                "fn f() {\n",
                "{\n",
                "let = ;\n",
                "}\n",
                "}\nfn after() {}\n",
            )]);
        },
    );
}

/// A declaration, a test or a call `below` all levels.
const BELOW: &[Form] = &[
    #[cfg(feature = "c-symbols")]
    form(
        "deep.c",
        "",
        "#if A\n",
        "/* Note. */\nint below(void) { return 1; }\n",
        "#endif\n",
        "",
    ),
    #[cfg(feature = "c-symbols")]
    form(
        "deep.c",
        "int f(int a) {\n",
        "{\n",
        "struct below { int x; } y;\n",
        "}\n",
        "return a; }\n",
    ),
    #[cfg(feature = "cpp-symbols")]
    form(
        "deep.cpp",
        "int f(int a) {\n",
        "{\n",
        "struct S { int below() { return 1; } };\n",
        "}\n",
        "return a; }\n",
    ),
    #[cfg(feature = "cpp-symbols")]
    form(
        "deep.cpp",
        "",
        "namespace {\n",
        "template <class T> int below() { return 1; }\n",
        "}\n",
        "",
    ),
    #[cfg(feature = "rust-symbols")]
    form(
        "deep.rs",
        "fn f() {\n",
        "{\n",
        "/// Note.\n#[test]\nfn below() { f(); }\n",
        "}\n",
        "}\n",
    ),
    #[cfg(feature = "rust-symbols")]
    form(
        "deep.rs",
        "fn f() {\n",
        "{\n",
        "impl A for B { fn below() {} }\n",
        "}\n",
        "}\n",
    ),
    #[cfg(feature = "typescript-symbols")]
    form(
        "deep.ts",
        "function f() {\n",
        "{\n",
        "// Note.\nclass C { @d() below() { f(); } }\n",
        "}\n",
        "}\n",
    ),
    #[cfg(feature = "typescript-symbols")]
    form(
        "deep.ts",
        "function f() {\n",
        "{\n",
        "it.skip('below', () => { f(); });\n",
        "}\n",
        "}\n",
    ),
    #[cfg(feature = "shell-symbols")]
    form(
        "deep.sh",
        "",
        "if true; then\n",
        "below() { true; }\n",
        "fi\n",
        "",
    ),
];

#[trace("FR-051-AC-75")]
#[test]
fn a_declaration_below_all_levels_is_the_one_of_a_shallow_file() {
    in_child(
        "a_declaration_below_all_levels_is_the_one_of_a_shallow_file",
        || reads_like_a_shallow_file(BELOW),
    );
}

/// A test, or where a test takes more than a function a declaration, that names a
/// requirement below all levels.
const TAGGED: &[Form] = &[
    #[cfg(feature = "c-symbols")]
    form(
        "deep.c",
        "",
        "#if A\n",
        "// implements: FR-001-AC-1\nint below(void) { return 1; }\n",
        "#endif\n",
        "",
    ),
    #[cfg(feature = "cpp-symbols")]
    form(
        "deep.cpp",
        "#include <gtest/gtest.h>\n",
        "namespace {\n",
        "// trace: FR-001-AC-1\nTEST(Suite, below) { }\n",
        "}\n",
        "",
    ),
    #[cfg(feature = "rust-symbols")]
    form(
        "deep.rs",
        "fn f() {\n",
        "{\n",
        "#[trace(\"FR-001-AC-1\")]\n#[test]\n#[ignore]\nfn below() {}\n",
        "}\n",
        "}\n",
    ),
    #[cfg(feature = "typescript-symbols")]
    form(
        "deep.ts",
        "",
        "{\n",
        "it.skip('below', () => {\ntrace(\"FR-001-AC-1\");\n});\n",
        "}\n",
        "",
    ),
    #[cfg(feature = "python-symbols")]
    form(
        "deep.py",
        "x = ",
        "(",
        "1",
        ")",
        "\n@pytest.mark.trace(\"FR-001-AC-1\")\ndef test_below():\n    pass\n",
    ),
    #[cfg(feature = "shell-symbols")]
    form(
        "deep.sh",
        "",
        "if true; then\n",
        "# implements: FR-001-AC-1\nbelow() { true; }\n",
        "fi\n",
        "",
    ),
];

#[trace("FR-051-AC-75")]
#[test]
fn a_claim_below_all_levels_is_the_one_of_a_shallow_file() {
    in_child(
        "a_claim_below_all_levels_is_the_one_of_a_shallow_file",
        || {
            use quire_rs::symbols::trace::bind;
            use quire_rs::traceability::TraceabilityModel;
            use serde_json::json;

            let form = |language: &str, pattern: &str| json!({ "name": language, "language": language, "pattern": pattern });
            let comment = |language: &str, word: &str| {
                let mut form = form(language, &format!(r"{word}:\s*(FR-[0-9]+-AC-[0-9]+)$"));
                form["syntax"] = json!("comment");
                form
            };
            let model: TraceabilityModel = serde_json::from_value(json!({ "trace_tags": {
                "markers": [
                    comment("cpp", r"//\s*trace"),
                    form("rust", r"#\[trace\(([^)]*)\)\]"),
                    form("typescript", r"\btrace\(([^)]*)\)"),
                    form("python", r"@pytest\.mark\.trace\(([^)]*)\)"),
                ],
                "implements": [
                    comment("c", r"//\s*implements"),
                    form("shell", r"#\s*implements:\s*(.+)$"),
                ],
            }}))
            .expect("a model");
            for form in TAGGED {
                let claims = |levels: usize, moved: &dyn Fn(usize) -> usize| {
                    let extraction = extract_with([(form.file, form.text(levels))]);
                    assert_eq!(errors(&extraction, form.file), [""; 0], "{}", form.file);
                    let graph = bind(&extraction, &model);
                    let verifies = graph.verifies.into_iter().map(|mut claim| {
                        claim.line = moved(claim.line);
                        format!("{claim:?}")
                    });
                    let implements = graph.implements.into_iter().map(|mut claim| {
                        claim.line = moved(claim.line);
                        format!("{claim:?}")
                    });
                    verifies.chain(implements).collect::<Vec<_>>()
                };
                let expected = claims(3, &|line| form.moved(line, LEVELS));
                assert_eq!(expected.len(), 1, "{}: {expected:?}", form.file);
                assert!(expected[0].contains("FR-001-AC-1"), "{expected:?}");
                assert_eq!(claims(LEVELS, &|line| line), expected, "{}", form.file);
            }
        },
    );
}

/// The schema library calls itself for each `$ref`, so a chain of files has a limit.
#[trace("FR-069-AC-58")]
#[test]
fn a_chain_of_schema_files_is_read_up_to_the_limit_and_reported_beyond_it() {
    in_child(
        "a_chain_of_schema_files_is_read_up_to_the_limit_and_reported_beyond_it",
        || {
            use quire_rs::semantic::compile_module_schema;
            use serde_json::{json, Value};
            const BASE: &str = "https://schemas.agent-ix.org/agent-ix/deep/1.0.0/";
            // A file with one reference adds one level, so the file limit is the one
            // that is met. A file that names several adds the levels of its list.
            let file = |number: usize, refs: Vec<usize>| {
                let mut schema = json!({
                    "$schema": "https://json-schema.org/draft/2020-12/schema",
                    "$id": format!("{BASE}{number}.json"),
                    "type": "string",
                });
                let mut refs: Vec<Value> = refs
                    .iter()
                    .map(|n| json!({ "$ref": format!("{BASE}{n}.json") }))
                    .collect();
                match refs.len() {
                    0 => {}
                    1 => schema["$ref"] = refs.remove(0)["$ref"].take(),
                    _ => schema["allOf"] = Value::Array(refs),
                }
                schema
            };
            // File `n` names file `n + 1`. The first one names either only the second,
            // or all others from the last one on, so that each is known before the
            // file that names it.
            let compile = |files: usize, last_first: bool| {
                let first = if last_first {
                    (1..files).rev().collect()
                } else {
                    vec![1]
                };
                let next = |name: &str| {
                    let number: usize = name.strip_suffix(".json")?.parse().ok()?;
                    let next = (number + 1 < files).then_some(number + 1);
                    Some(Ok(file(number, next.into_iter().collect())))
                };
                compile_module_schema(&file(0, first), &next, BASE)
            };
            for last_first in [false, true] {
                let schema = compile(128, last_first).expect("it compiles");
                assert!(schema.is_valid(&json!("text")) && !schema.is_valid(&json!(1)));
                for files in [129, LEVELS] {
                    let failure = compile(files, last_first).expect_err("refused");
                    let reason = format!("{failure:?}");
                    assert!(
                        reason.contains("semantic.schema-ref-depth") && reason.contains(BASE),
                        "{files} files: {reason}"
                    );
                }
            }
        },
    );
}

/// A schema without a `semantic` block can name files by URL, and schemas inside it
/// by an id of their own.
#[cfg(feature = "resolve-file")]
#[trace("FR-069-AC-58")]
#[test]
fn a_chain_of_urls_is_read_up_to_the_limit_and_reported_beyond_it() {
    in_child(
        "a_chain_of_urls_is_read_up_to_the_limit_and_reported_beyond_it",
        || {
            use quire_rs::loader::compile::compile_schema;
            use serde_json::{json, Map, Value};
            let root = tempfile::tempdir().expect("a directory");
            let url = |file: usize| format!("file://{}/{file}.json", root.path().display());
            let files = |count: usize| {
                for file in 1..count {
                    let schema = match file + 1 {
                        next if next == count => json!({ "type": "string" }),
                        next => json!({ "$ref": url(next) }),
                    };
                    let path = root.path().join(format!("{file}.json"));
                    std::fs::write(path, schema.to_string()).expect("a schema file");
                }
                compile_schema(&json!({ "$ref": url(1) }))
            };
            let ids = |count: usize| {
                let mut inner = Map::new();
                for id in 1..count {
                    let mut schema = match id + 1 {
                        next if next == count => json!({ "type": "string" }),
                        next => json!({ "$ref": format!("u:{next}") }),
                    };
                    schema["$id"] = json!(format!("u:{id}"));
                    inner.insert(id.to_string(), schema);
                }
                compile_schema(&json!({
                    "$schema": "https://json-schema.org/draft/2020-12/schema",
                    "$ref": "u:1",
                    "$defs": Value::Object(inner),
                }))
            };
            // In draft 7 a `$ref` hides the id beside it, so `#` still means the whole file.
            let hidden_ids = |count: usize| {
                let mut inner = Map::new();
                for id in 1..count {
                    let mut schema = match id + 1 {
                        next if next == count => json!({ "type": "string" }),
                        next => json!({ "$ref": format!("#/definitions/{next}") }),
                    };
                    schema["$id"] = json!(format!("https://x.y/{id}.json"));
                    inner.insert(id.to_string(), schema);
                }
                compile_schema(&json!({
                    "$schema": "http://json-schema.org/draft-07/schema#",
                    "$ref": "#/definitions/1",
                    "definitions": Value::Object(inner),
                }))
            };
            type Compile<'a> = &'a dyn Fn(usize) -> Result<jsonschema::Validator, String>;
            let kinds: [(Compile, usize, &str); 3] = [
                (&files, 128, "is file 129 of one schema"),
                (&ids, 256, "nests deeper than 256 levels"),
                (&hidden_ids, 256, "nests deeper than 256 levels"),
            ];
            for (compile, limit, reason) in kinds {
                let schema = compile(limit).expect("it compiles");
                assert!(schema.is_valid(&json!("text")) && !schema.is_valid(&json!(1)));
                for count in [limit + 1, LEVELS] {
                    let found = compile(count).expect_err("refused");
                    assert!(found.contains(reason), "{count}: {found}");
                }
            }
        },
    );
}

/// Many schemas that name one another nest no deeper than one way through them.
#[trace("FR-069-AC-58")]
#[test]
fn a_wide_schema_that_names_itself_is_read() {
    in_child("a_wide_schema_that_names_itself_is_read", || {
        use quire_rs::loader::compile::compile_schema;
        use serde_json::{json, Map};
        const OPERATORS: usize = 1_000;
        let mut defs = Map::new();
        for operator in 0..OPERATORS {
            let any = json!({ "type": "array", "items": { "$ref": "#/$defs/any" } });
            let name = operator.to_string();
            let schema = json!({ "properties": { name.as_str(): any }, "required": [name] });
            defs.insert(operator.to_string(), schema);
        }
        let operators = (0..OPERATORS).map(|name| json!({ "$ref": format!("#/$defs/{name}") }));
        let operators: Vec<_> = operators.collect();
        defs.insert("any".to_string(), json!({ "anyOf": operators }));
        let schema = compile_schema(&json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$ref": "#/$defs/any",
            "$defs": defs,
        }));
        let schema = schema.expect("it compiles");
        assert!(schema.is_valid(&json!({ "7": [{ "999": [] }] })));
        assert!(!schema.is_valid(&json!({ "7": [{ "1000": [] }] })));
    });
}

/// The same for the schemas inside one file, each named by the one before it.
#[trace("FR-069-AC-58")]
#[test]
fn a_chain_inside_a_schema_file_is_read_up_to_the_limit_and_reported_beyond_it() {
    in_child(
        "a_chain_inside_a_schema_file_is_read_up_to_the_limit_and_reported_beyond_it",
        || {
            use quire_rs::semantic::compile_module_schema;
            use serde_json::{json, Map, Value};
            const ID: &str = "https://schemas.agent-ix.org/agent-ix/deep/1.0.0/Deep.json";
            type Wrap = fn(Value) -> Value;
            // What holds each reference, and how many levels lead to what it names.
            let wraps: [(Wrap, usize); 4] = [
                (|link| link, 1),
                (|link| json!({ "not": { "not": link } }), 3),
                (|link| json!({ "allOf": [link] }), 3),
                (|link| json!({ "anyOf": [{ "allOf": [link] }] }), 5),
            ];
            let compile = |wrap: Wrap, keyword: &str, hops: usize| {
                let link = |hop: usize| {
                    let to = match keyword {
                        "$dynamicRef" => format!("#a{hop}"),
                        _ => format!("#/$defs/{hop}"),
                    };
                    wrap(json!({ keyword: to }))
                };
                let mut defs = Map::new();
                for hop in 1..=hops {
                    let mut schema = match hop {
                        last if last == hops => json!({ "type": "string" }),
                        _ => link(hop + 1),
                    };
                    schema["$dynamicAnchor"] = json!(format!("a{hop}"));
                    defs.insert(hop.to_string(), schema);
                }
                let mut schema = link(1);
                schema["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
                schema["$id"] = json!(ID);
                schema["$defs"] = Value::Object(defs);
                compile_module_schema(&schema, &|_| None, "https://schemas.agent-ix.org/")
            };
            for keyword in ["$ref", "$dynamicRef"] {
                for (wrap, levels) in wraps {
                    // The last schema has one level itself.
                    let hops = (256 - 1) / levels;
                    let schema = compile(wrap, keyword, hops).expect("it compiles");
                    assert!(schema.is_valid(&json!("text")) && !schema.is_valid(&json!(1)));
                    assert!(schema.validate(&json!(1)).is_err());
                    for hops in [hops + 1, LEVELS] {
                        let failure = compile(wrap, keyword, hops).expect_err("refused");
                        let reason = format!("{failure:?}");
                        assert!(
                            reason.contains("semantic.schema-ref-depth") && reason.contains(ID),
                            "{hops} times {levels} levels: {reason}"
                        );
                    }
                }
            }
        },
    );
}

/// Declarations that name what they enclose. Main read up to about 1500 of them on
/// an 8 MiB stack.
const NAMED: &[Form] = &[
    #[cfg(feature = "c-symbols")]
    form(
        "deep.c",
        "",
        "struct S { ",
        "int x;",
        " } y;",
        "\nint after(void) { return 1; }\n",
    ),
    #[cfg(feature = "cpp-symbols")]
    form(
        "deep.cpp",
        "",
        "namespace n {\n",
        "",
        "}\n",
        "int after() { return 1; }\n",
    ),
    #[cfg(feature = "cpp-symbols")]
    form(
        "deep.cpp",
        "",
        "class C { ",
        "",
        "};\n",
        "int after() { return 1; }\n",
    ),
    #[cfg(feature = "rust-symbols")]
    form("deep.rs", "", "mod m {\n", "", "}\n", "fn after() {}\n"),
    #[cfg(feature = "rust-symbols")]
    form("deep.rs", "", "fn f() {\n", "", "}\n", "fn after() {}\n"),
    #[cfg(feature = "rust-symbols")]
    form(
        "deep.rs",
        "proptest! {\n",
        "fn f() {\n",
        "",
        "}\n",
        "}\nfn after() {}\n",
    ),
    #[cfg(feature = "typescript-symbols")]
    form(
        "deep.ts",
        "",
        "describe('s', () => {\n",
        "",
        "});\n",
        "function after() {}\n",
    ),
    #[cfg(feature = "typescript-symbols")]
    form(
        "deep.ts",
        "",
        "function f() {\n",
        "",
        "}\n",
        "function after() {}\n",
    ),
    #[cfg(feature = "shell-symbols")]
    form(
        "deep.sh",
        "",
        "f() {\n",
        "true\n",
        "}\n",
        "after() { true; }\n",
    ),
];

#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn nested_named_declarations_are_read_up_to_the_limit() {
    in_child("nested_named_declarations_are_read_up_to_the_limit", || {
        for form in NAMED {
            let label = format!("{} {:?}", form.file, form.open);
            let flat = names(&extract_with([(form.file, form.text(0))]), form.file);
            for levels in [3, 4096] {
                let deep = extract_with([(form.file, form.text(levels))]);
                assert_eq!(errors(&deep, form.file), [""; 0], "{label}");
                let found = names(&deep, form.file);
                assert_eq!(found.len(), flat.len() + levels, "{label}");
                assert!(found.iter().any(|name| name == "after"), "{label}");
            }
        }
    });
}

#[trace("FR-051-AC-75", "FR-051-AC-9", "FR-051-CON-2")]
#[test]
fn nested_named_declarations_beyond_the_limit_are_reported() {
    in_child(
        "nested_named_declarations_beyond_the_limit_are_reported",
        || {
            for levels in [4097, LEVELS] {
                is_reported(NAMED, levels, "nested in 4096 or more others");
            }
        },
    );
}

#[cfg(feature = "typescript-symbols")]
#[trace("FR-051-AC-75", "FR-051-AC-9")]
#[test]
fn curried_calls_are_read_up_to_the_limit_and_reported_beyond_it() {
    in_child(
        "curried_calls_are_read_up_to_the_limit_and_reported_beyond_it",
        || {
            let curried = form("deep.ts", "x", "(1)", "", "", ";\nfunction after() {}\n");
            let deep = extract_with([(curried.file, curried.text(4097))]);
            assert_eq!(errors(&deep, curried.file), [""; 0]);
            assert!(names(&deep, curried.file).iter().any(|n| n == "after"));
            is_reported(&[curried], LEVELS, "nested in 4096 or more others");
        },
    );
}

/// The Python grammar takes no more than some hundred indentations.
#[cfg(feature = "python-symbols")]
#[trace("FR-051-AC-75", "FR-051-AC-9")]
#[test]
fn python_blocks_deeper_than_the_grammar_allows_are_reported() {
    in_child(
        "python_blocks_deeper_than_the_grammar_allows_are_reported",
        || {
            let blocks = |levels: usize| {
                let mut text: String = (0..levels)
                    .map(|level| format!("{}if a:\n", " ".repeat(level)))
                    .collect();
                text.push_str(&" ".repeat(levels));
                text.push_str("pass\ndef after():\n    pass\n");
                text
            };
            let read = extract_with([("deep.py", blocks(100))]);
            assert_eq!(errors(&read, "deep.py"), [""; 0]);
            assert!(names(&read, "deep.py").iter().any(|n| n == "after"));
            let deep = extract_with([("deep.py", blocks(3000))]);
            assert_eq!(errors(&deep, "deep.py").len(), 1);
        },
    );
}

/// Caller search reads the same tree again (FR-099-AC-9).
#[cfg(feature = "rust-symbols")]
#[trace("FR-051-AC-75", "FR-099-AC-9")]
#[test]
fn a_caller_deeper_than_the_stack_is_found() {
    in_child("a_caller_deeper_than_the_stack_is_found", || {
        use quire_rs::impact::{analyze, FileChange, ImpactInput, LineRange, SourceSnapshot};
        use quire_rs::traceability::{SourceLanguage, TraceMarkerForm, TraceabilityModel};
        use std::collections::{BTreeMap, BTreeSet};

        let mut model = TraceabilityModel::default();
        model.trace_tags.implements.push(TraceMarkerForm {
            syntax: None,
            name: "rust-implements-trailer".to_string(),
            language: SourceLanguage::Rust,
            pattern: r"Implements: ([A-Za-z0-9-]+)".to_string(),
            template: None,
            entry_paths: None,
        });
        let search = |body: &str| {
            let source =
                format!("fn changed() {{}}\n/// Implements: FR-001\nfn caller() {{\n{body}\n}}\n");
            let snapshot = |revision: &str, source: &str| SourceSnapshot {
                revision: revision.into(),
                files: BTreeMap::from([("src/lib.rs".into(), source.into())]),
            };
            let report = analyze(ImpactInput {
                base: Some(&snapshot("base", "")),
                head: Some(&snapshot("head", &source)),
                changes: &[FileChange {
                    path: "src/lib.rs".into(),
                    base: None,
                    head: Some(LineRange { start: 1, end: 1 }),
                }],
                traceability: &model,
                available_spec_ids: &BTreeSet::from(["FR-001".to_string()]),
                unavailable_spec_ids: &BTreeSet::new(),
                caller_search_depth: Some(1),
            })
            .expect("a report");
            let search = &report.caller_searches[0];
            let unresolved = search.unresolved_calls.iter();
            let unresolved = unresolved.map(|call| (call.callee.clone(), call.reason.clone()));
            (
                search.linked_callers.len(),
                unresolved.collect::<BTreeSet<_>>(),
            )
        };
        let nest = |open: &str, middle: &str, close: &str| {
            [&open.repeat(LEVELS), middle, &close.repeat(LEVELS)].concat()
        };
        let one = |callee: &str, reason: &str| {
            (
                0,
                BTreeSet::from([(callee.to_string(), reason.to_string())]),
            )
        };
        assert_eq!(
            search(&nest("{ let a = b(1);\n", "changed();", "}\n")),
            (1, BTreeSet::new())
        );
        assert_eq!(
            search(&nest("if a(", "changed()", ") { }")),
            (1, BTreeSet::new())
        );
        assert_eq!(
            search(&format!(
                "let changed = 1; {}",
                nest("{", "changed();", "}")
            )),
            one("changed", "local-binding-shadows-symbol")
        );
        assert_eq!(
            search(&nest("match a { c if ", "changed()", " => (), }\n")),
            (1, BTreeSet::new())
        );
        // Each condition holds all conditions inside it, and what they bind.
        assert_eq!(
            search(&nest(
                "if { if let changed = a { } ",
                "true",
                " } { changed(); }"
            )),
            one("changed", "local-binding-shadows-symbol")
        );
        // The callee of each call holds all calls before it.
        let chain = format!("a{}.changed();", ".b()".repeat(LEVELS));
        assert_eq!(
            search(&chain),
            one("...changed", "method-call-needs-type-resolution")
        );
        let chain = format!("a{}.changed();", ".b()".repeat(500));
        assert_eq!(
            search(&chain),
            one(
                chain.trim_end_matches("();"),
                "method-call-needs-type-resolution"
            )
        );
    });
}

/// Constructs that may enclose one another, each with the symbols it declares.
struct Mix {
    file: &'static str,
    head: &'static str,
    forms: &'static [(&'static str, &'static str, usize)],
    middle: &'static str,
    tail: &'static str,
}

const MIXES: &[Mix] = &[
    #[cfg(feature = "c-symbols")]
    Mix {
        file: "mixed.c",
        head: "int f(int a) {\n",
        forms: &[
            ("{ ", " }", 0),
            ("if (a) { ", " }", 0),
            ("if (a) { } else { ", " }", 0),
            ("do { ", " } while (a);", 0),
            ("switch (a) { case 1: ", " }", 0),
            ("\n#if A\n", "\n#endif\n", 0),
            ("a = ((((1)))); ", "", 0),
        ],
        middle: "a--;",
        tail: "\n}\nint after(void) { return 1; }\n",
    },
    #[cfg(feature = "cpp-symbols")]
    Mix {
        file: "mixed.cpp",
        head: "int f(int a) {\n",
        forms: &[
            ("{ ", " }", 0),
            ("if (a) { } else { ", " }", 0),
            ("try { ", " } catch (...) { }", 0),
            ("auto l = [&] { ", " };", 0),
            ("g([&](int a) { ", " });", 0),
            ("for (int b : c) { ", " }", 0),
        ],
        middle: "a--;",
        tail: "\n}\nint after() { return 1; }\n",
    },
    #[cfg(feature = "rust-symbols")]
    Mix {
        file: "mixed.rs",
        head: "fn f(a: bool) {\n",
        forms: &[
            ("{ ", " }", 0),
            ("if a { } else { ", " }", 0),
            ("match a { _ => { ", " } }", 0),
            ("let _ = || { ", " };", 0),
            ("fn g() { ", " }", 1),
            ("mod m { fn g() { ", " } }", 2),
        ],
        middle: "a;",
        tail: "\n}\nfn after() {}\n",
    },
    #[cfg(feature = "typescript-symbols")]
    Mix {
        file: "mixed.ts",
        head: "function f(a) {\n",
        forms: &[
            ("{ ", " }", 0),
            ("if (a) { } else { ", " }", 0),
            ("try { ", " } finally { }", 0),
            ("g(() => { ", " });", 0),
            ("const c = () => { ", " };", 1),
            ("describe('s', () => { ", " });", 1),
            ("class C { m() { ", " } }", 2),
        ],
        middle: "a--;",
        tail: "\n}\nfunction after() {}\n",
    },
    #[cfg(feature = "python-symbols")]
    Mix {
        file: "mixed.py",
        head: "x = ",
        forms: &[
            ("(", ")", 0),
            ("[", "]", 0),
            ("{1: ", "}", 0),
            ("f(a=", ")", 0),
            ("not ", "", 0),
            ("(lambda: ", ")", 0),
        ],
        middle: "1",
        tail: "\ndef after():\n    pass\n",
    },
    #[cfg(feature = "shell-symbols")]
    Mix {
        file: "mixed.sh",
        head: "",
        forms: &[
            ("{ ", "\n}\n", 0),
            ("( ", "\n)\n", 0),
            ("if true; then ", "\nfi\n", 0),
            ("while true; do ", "\ndone\n", 0),
            ("g() { ", "\n}\n", 1),
        ],
        middle: "true",
        tail: "\nafter() { true; }\n",
    },
];

/// Any mix of nested constructs is read, with the symbols it declares.
#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn generated_deep_mixes_are_read_with_their_symbols() {
    in_child("generated_deep_mixes_are_read_with_their_symbols", || {
        let config = ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::with_cases(16)
        };
        let choices = proptest::collection::vec(any::<prop::sample::Index>(), 1..12);
        proptest!(config, |(choices in choices, levels in 0_usize..2000)| {
            let mixed = |mix: &Mix, levels: usize| {
                let picked: Vec<_> = choices
                    .iter()
                    .map(|choice| choice.get(mix.forms))
                    .cycle()
                    .take(levels)
                    .collect();
                let open: String = picked.iter().map(|form| form.0).collect();
                let close: String = picked.iter().rev().map(|form| form.1).collect();
                let declared: usize = picked.iter().map(|form| form.2).sum();
                (
                    [mix.head, &open, mix.middle, &close, mix.tail].concat(),
                    declared,
                )
            };
            for mix in MIXES {
                let flat = extract_with([(mix.file, mixed(mix, 0).0)]);
                let (text, declared) = mixed(mix, levels);
                let deep = extract_with([(mix.file, text)]);
                prop_assert_eq!(errors(&deep, mix.file), [""; 0], "{}", mix.file);
                prop_assert_eq!(
                    names(&deep, mix.file).len(),
                    names(&flat, mix.file).len() + declared,
                    "{}",
                    mix.file
                );
            }
        });
    });
}

/// One deep file per language, each with the symbol `after` below the nesting.
#[cfg(all(
    feature = "rust-symbols",
    feature = "typescript-symbols",
    feature = "python-symbols"
))]
fn chains() -> Vec<(&'static str, String)> {
    [
        #[cfg(feature = "c-symbols")]
        form(
            "deep.c",
            "int x = 1",
            " + 1",
            "",
            "",
            ";\nint after(void) { return 1; }\n",
        ),
        #[cfg(feature = "cpp-symbols")]
        form(
            "deep.cpp",
            "int x = 1",
            " << 1",
            "",
            "",
            ";\nint after() { return 1; }\n",
        ),
        form(
            "deep.rs",
            "fn f() { let x = b",
            ".a()",
            "",
            "",
            "; }\nfn after() {}\n",
        ),
        form(
            "deep.ts",
            "export const x = b",
            ".a()",
            "",
            "",
            ";\nfunction after() {}\n",
        ),
        form(
            "deep.py",
            "x = 1",
            " + 1",
            "",
            "",
            "\ndef after():\n    pass\n",
        ),
        #[cfg(feature = "shell-symbols")]
        form("deep.sh", "", "( ", "true", " )", "\nafter() { true; }\n"),
    ]
    .iter()
    .map(|form| (form.file, form.text(LEVELS)))
    .collect()
}

/// Trace binding and coverage of a tree with deep files are those of its other
/// files, with the claims of the deep files added.
#[cfg(all(
    feature = "rust-symbols",
    feature = "typescript-symbols",
    feature = "python-symbols"
))]
#[trace("FR-051-AC-75", "FR-051-CON-2")]
#[test]
fn trace_and_coverage_hold_beside_deep_files() {
    in_child("trace_and_coverage_hold_beside_deep_files", || {
        use quire_rs::symbols::{extract_tree_excluding, trace::bind};
        use quire_rs::{Registry, Spec};
        use std::path::Path;

        fn copy(from: &Path, to: &Path) {
            std::fs::create_dir_all(to).expect("a directory");
            for entry in std::fs::read_dir(from).expect("the fixture") {
                let entry = entry.expect("an entry");
                let target = to.join(entry.file_name());
                if entry.path().is_dir() {
                    copy(&entry.path(), &target);
                } else {
                    std::fs::copy(entry.path(), target).expect("a copy");
                }
            }
        }
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/coverage_baseline");
        let root = tempfile::tempdir().expect("a directory");
        copy(&fixture.join("scope"), root.path());
        let registry = Registry::load_module(&fixture.join("module")).expect("the module");
        let model = registry.traceability().cloned().unwrap_or_default();
        let read = || {
            let extraction = extract_tree_excluding(root.path(), &[Path::new("spec")]);
            let graph = bind(&extraction, &model);
            let spec = Spec::from_path(&root.path().join("spec"));
            let coverage = quire_rs::coverage::compute(&spec, &registry, &graph, root.path());
            let coverage = coverage.expect("a report").to_json();
            (extraction, graph.verifies, coverage)
        };
        let (before, claims, coverage) = read();
        assert!(!claims.is_empty());
        for (file, text) in chains() {
            std::fs::write(root.path().join(file), text).expect("a deep file");
        }
        let (after, claims_after, coverage_after) = read();
        assert_eq!(claims_after, claims);
        assert_eq!(coverage_after, coverage);
        let said = |extraction: &SymbolExtraction| -> Vec<String> {
            let diagnostics = extraction.diagnostics.iter();
            diagnostics.map(|found| found.reason.clone()).collect()
        };
        assert_eq!(said(&after), said(&before));
        for (file, _) in chains() {
            assert!(
                names(&after, file).iter().any(|name| name == "after"),
                "{file}"
            );
        }
    });
}

/// Markdown is read by line and sections nest by heading level, so only the front
/// matter nests. Its reader refuses what it cannot hold.
#[trace("FR-051-AC-75")]
#[test]
fn documents_nested_deeper_than_the_stack_do_not_overflow_it() {
    in_child(
        "documents_nested_deeper_than_the_stack_do_not_overflow_it",
        || {
            use quire_rs::{extract_frontmatter, parse_document, FrontmatterStatus};
            for body in ["> ", "- ", "  ", "* > ", "[", "**", "<div>"] {
                let deep = body.repeat(LEVELS);
                let text = format!("# Title\n\n{deep}end\n\n## Last\n\ntext\n");
                let document = parse_document(&text);
                assert_eq!(document.sections[0].children.len(), 1, "{body:?}");
            }
            let status = |value: &str| {
                extract_frontmatter(&format!("---\nid: A\nx: {value}\n---\n# Title\n")).status
            };
            for (open, close) in [("[", "]"), ("{a: ", "}"), ("- ", "")] {
                let nested = |levels: usize| {
                    ["\n  ", &open.repeat(levels), "1", &close.repeat(levels)].concat()
                };
                assert_eq!(status(&nested(100)), FrontmatterStatus::Present, "{open:?}");
                assert_eq!(
                    status(&nested(LEVELS)),
                    FrontmatterStatus::Malformed,
                    "{open:?}"
                );
            }
            let blocks: String = (1..3000)
                .map(|level| format!("\n{}a:", " ".repeat(level)))
                .collect();
            assert_eq!(status(&blocks), FrontmatterStatus::Malformed);
        },
    );
}

/// A recursive schema goes round its cycle once for each level of the document, so
/// the levels the library calls itself for are far more than the schema nests.
#[trace("FR-069-AC-59")]
#[test]
fn a_recursive_schema_over_a_deep_document_is_validated() {
    in_child(
        "a_recursive_schema_over_a_deep_document_is_validated",
        || {
            use quire_rs::{validate, validate_document, Registry, ValidationReason};
            use serde_json::{json, Map, Value};
            const DEFINITIONS: usize = 200;
            const DOCUMENT: usize = 100;

            let mut defs = Map::new();
            for definition in 1..DEFINITIONS {
                let next = format!("#/definitions/{}", definition + 1);
                defs.insert(definition.to_string(), json!({ "$ref": next }));
            }
            defs.insert(
                DEFINITIONS.to_string(),
                json!({
                    "type": ["object", "integer"],
                    "properties": { "a": { "$ref": "#/definitions/1" } },
                }),
            );
            let schema = json!({
                "type": "object",
                "properties": { "x": { "$ref": "#/definitions/1" } },
                "definitions": Value::Object(defs),
            });

            let root = tempfile::tempdir().expect("a directory");
            std::fs::create_dir(root.path().join("schemas")).expect("schemas");
            std::fs::write(root.path().join("schemas/chain.json"), schema.to_string())
                .expect("a schema file");
            std::fs::write(
                root.path().join("manifest.yaml"),
                "name: deep\nversion: 0.1.0\ndescription: deep\narchetypes:\n\
                 - name: chain\n  frontmatter_schema_ref: schemas/chain.json\n",
            )
            .expect("a manifest");
            let registry = Registry::load_module(root.path()).expect("the module loads");
            let archetype = registry.archetype("chain").expect("the archetype");

            let errors = |levels: usize, leaf: &str| {
                let value = ["{a: ".repeat(levels), leaf.into(), "}".repeat(levels)].concat();
                let text = format!("---\nx: {value}\n---\n# Deep\n");
                let found = validate_document(archetype, &text).errors;
                found
                    .into_iter()
                    .filter(|error| error.reason == ValidationReason::Frontmatter)
                    .map(|error| error.message)
                    .collect::<Vec<_>>()
            };
            assert_eq!(errors(DOCUMENT, "1"), Vec::<String>::new());
            let found = errors(DOCUMENT, "no");
            assert!(
                found.len() == 1 && found[0].contains("is not of type"),
                "{found:?}"
            );

            // A value deeper than any document that can be read is refused, not passed.
            let mut value = json!(1);
            for _ in 0..200 {
                value = json!({ "a": value });
            }
            let refused = validate(archetype, &json!({ "x": value })).expect_err("refused");
            let reason = refused.to_string();
            assert!(reason.contains("nests deeper than 160 levels"), "{reason}");
        },
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-75")]
#[test]
fn cpp_templates_in_a_variable_type_are_read_to_the_stated_depths() {
    let at_file_level = form(
        "deep.cpp",
        "",
        "A<",
        "int",
        ">",
        " x;\nint after() { return 1; }\n",
    );
    let in_a_body = form(
        "deep.cpp",
        "void f() { ",
        "A<",
        "int",
        ">",
        " x; }\nint after() { return 1; }\n",
    );
    for (form, levels) in [(&at_file_level, 8), (&in_a_body, 768)] {
        let extraction = extract_with([(form.file, form.text(levels))]);
        assert_eq!(errors(&extraction, form.file), [""; 0], "{levels}");
        assert!(names(&extraction, form.file).contains(&"after".to_string()));
    }
    is_reported(&[at_file_level], 16, "unresolvable declaration structure");
}
