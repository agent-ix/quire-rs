//! Source nested far deeper than the call stack allows (FR-051-AC-75).
//!
//! A stack overflow aborts the process, so every test runs in a child process, on
//! a thread with the 2 MiB stack that worker threads and foreign callers have.

use ix_trace_rs::trace;
use proptest::prelude::*;
use quire_rs::symbols::{extract_tree, DiagnosticSeverity, SymbolExtraction};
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

/// Every form gives the symbols it gives at three levels, and no error.
fn reads_like_a_shallow_file(forms: &[Form]) {
    for form in forms {
        let shallow = extract_with([(form.file, form.text(3))]);
        let deep = extract_with([(form.file, form.text(LEVELS))]);
        let expected = names(&shallow, form.file);
        let label = format!("{} {:?}", form.file, form.open);
        assert!(expected.iter().any(|name| name == "after"), "{label}");
        assert_eq!(errors(&deep, form.file), [""; 0], "{label}");
        assert_eq!(names(&deep, form.file), expected, "{label}");
    }
}

/// Every form gives one error that names the file, and no symbol.
#[cfg(any(
    feature = "c-symbols",
    feature = "cpp-symbols",
    feature = "rust-symbols",
    feature = "typescript-symbols"
))]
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

/// What stands below all levels is read in a time that fits the file. A tree-sitter
/// node finds its parent and siblings from the root, so to climb from one
/// declaration cost the square of its depth.
#[trace("FR-051-AC-75")]
#[test]
fn a_declaration_below_all_levels_is_read_in_linear_time() {
    in_child(
        "a_declaration_below_all_levels_is_read_in_linear_time",
        || {
            use quire_rs::impact::{analyze, FileChange, ImpactInput, LineRange, SourceSnapshot};
            use quire_rs::symbols::{extract_file, language_of};
            use quire_rs::traceability::TraceabilityModel;
            use std::collections::{BTreeMap, BTreeSet};
            use std::time::{Duration, Instant};

            for form in BELOW {
                let label = format!("{} {:?}", form.file, form.middle);
                let language = language_of(form.file.as_ref()).expect("a source file");
                let line_of = |text: &str| {
                    let before = &text[..text.find("below").expect("the name")];
                    before.matches('\n').count() + 1
                };
                let read = |levels: usize| {
                    let text = form.text(levels);
                    let snapshot = |revision: &str, text: &str| SourceSnapshot {
                        revision: revision.into(),
                        files: BTreeMap::from([(form.file.into(), text.into())]),
                    };
                    let (base, head) = (snapshot("base", ""), snapshot("head", &text));
                    let mut fastest = Duration::MAX;
                    for _ in 0..3 {
                        let start = Instant::now();
                        let extraction = extract_file(form.file, language, &text);
                        analyze(ImpactInput {
                            base: Some(&base),
                            head: Some(&head),
                            changes: &[FileChange {
                                path: form.file.into(),
                                base: None,
                                head: Some(LineRange {
                                    start: 1,
                                    end: text.lines().count(),
                                }),
                            }],
                            traceability: &TraceabilityModel::default(),
                            available_spec_ids: &BTreeSet::new(),
                            unavailable_spec_ids: &BTreeSet::new(),
                            caller_search_depth: Some(1),
                        })
                        .expect("a report");
                        fastest = fastest.min(start.elapsed());
                        assert_eq!(errors(&extraction, form.file), [""; 0], "{label}");
                        let mut symbols = extraction.symbols.iter();
                        let below = symbols.find(|symbol| symbol.qualified_name.contains("below"));
                        let below = below.unwrap_or_else(|| panic!("{label} is lost"));
                        assert_eq!(below.line, line_of(&text), "{label}");
                    }
                    fastest
                };
                let (short, long) = (read(LEVELS / 20), read(LEVELS));
                assert!(long < short * 100, "{label} took {short:?}, then {long:?}");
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
                is_reported(NAMED, levels, "nested in more than 4096 others");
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
            is_reported(&[curried], LEVELS, "nested in more than 4096 others");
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
        let chain = format!("a{}.changed();", ".b()".repeat(4096));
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
