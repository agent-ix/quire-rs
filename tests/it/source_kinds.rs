//! Which source files the extractor reads, and which it names without reading
//! them (FR-051-AC-60, AC-85, AC-86, AC-90).

use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::symbols::{
    extract_tree, extract_tree_scoped, language_of, DiagnosticSeverity, SymbolExtraction,
};
use quire_rs::traceability::SourceLanguage;

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("a directory")).expect("fixture directory");
    fs::write(path, text).expect("fixture file");
}

fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("fixture root");
    for (path, text) in files {
        write(root.path(), path, text);
    }
    root
}

/// The paths named as known but not read. Each has one warning and no symbol.
fn named(extraction: &SymbolExtraction) -> Vec<&str> {
    extraction
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.reason.starts_with("source-kind-not-read: "))
        .map(|diagnostic| {
            assert_eq!(diagnostic.severity, DiagnosticSeverity::Warning);
            assert!(
                diagnostic.reason.contains(&diagnostic.path),
                "{}",
                diagnostic.reason
            );
            assert!(extraction
                .symbols
                .iter()
                .all(|symbol| symbol.path != diagnostic.path));
            diagnostic.path.as_str()
        })
        .collect()
}

const CPP_EXTENSIONS: [&str; 20] = [
    "cc", "cpp", "cxx", "c++", "cp", "C", "CPP", "hh", "hpp", "hxx", "h++", "hp", "H", "HPP",
    "inl", "ipp", "tcc", "tpp", "txx", "icc",
];

#[trace("FR-051-AC-60")]
#[test]
fn every_cpp_extension_has_a_decided_reading() {
    for extension in CPP_EXTENSIONS {
        assert_eq!(
            language_of(Path::new(&format!("src/lamp.{extension}"))),
            Some(SourceLanguage::Cpp),
            "{extension}"
        );
    }
    // Case separates only these two from C++.
    for extension in ["c", "h"] {
        assert_eq!(
            language_of(Path::new(&format!("src/lamp.{extension}"))),
            Some(SourceLanguage::C),
            "{extension}"
        );
    }
}

#[cfg(not(feature = "cpp-symbols"))]
#[trace("FR-051-AC-29", "FR-051-AC-60")]
#[test]
fn a_build_without_the_cpp_adapter_refuses_a_tree_with_a_fragment() {
    for path in ["src/lamp.inl", "src/lamp.C", "src/lamp.icc"] {
        let root = tree(&[(path, "int lamp;\n"), ("src/a.py", "a = 1\n")]);
        let extraction = extract_tree(root.path());
        assert_eq!(extraction.unavailable_languages, [SourceLanguage::Cpp]);
        assert!(extraction.require_available().is_err(), "{path}");
        assert!(extraction.diagnostics.is_empty(), "{path}");
    }
}

/// Each language that is read, with one of its extensions in other letter case.
const OTHER_CASE: [(&str, SourceLanguage); 12] = [
    ("src/a.RS", SourceLanguage::Rust),
    ("src/b.Py", SourceLanguage::Python),
    ("src/c.TS", SourceLanguage::Typescript),
    ("src/d.TSX", SourceLanguage::Typescript),
    ("src/e.MJS", SourceLanguage::Typescript),
    ("src/f.CPP", SourceLanguage::Cpp),
    ("src/g.C", SourceLanguage::Cpp),
    ("src/h.H", SourceLanguage::Cpp),
    ("src/i.SH", SourceLanguage::Shell),
    ("src/j.QSL", SourceLanguage::Qsl),
    ("src/k.Native", SourceLanguage::Qsl),
    ("src/l.LEAN", SourceLanguage::Lean),
];

#[trace("FR-051-AC-34", "FR-051-AC-90")]
#[test]
fn letter_case_does_not_count_in_an_extension_of_any_language() {
    for (path, language) in OTHER_CASE {
        assert_eq!(language_of(Path::new(path)), Some(language), "{path}");
        let lower = path.to_ascii_lowercase();
        let expected = match lower.as_str() {
            "src/g.c" | "src/h.h" => SourceLanguage::C,
            _ => language,
        };
        assert_eq!(language_of(Path::new(&lower)), Some(expected), "{lower}");
    }
}

#[cfg(all(
    feature = "rust-symbols",
    feature = "typescript-symbols",
    feature = "shell-symbols"
))]
#[trace("FR-051-AC-34", "FR-051-AC-90")]
#[test]
fn a_file_with_an_upper_case_extension_gives_its_symbols() {
    const JSX: &str = "\nexport function ready() { return <b>text</b>; }\n";
    const TYPESCRIPT: &str = "\nexport function ready(): number { return 1 as number; }\n";
    const CASES: [(&str, &str, &[&str]); 7] = [
        ("src/a.RS", "fn ready() {}\n", &["ready"]),
        (
            "src/b.PY",
            "\ndef ready():\n    pass\n",
            &["src.b", "ready"],
        ),
        ("src/c.TS", TYPESCRIPT, &["src/c", "ready"]),
        ("src/d.TSX", JSX, &["src/d", "ready"]),
        ("src/e.JS", JSX, &["src/e", "ready"]),
        (
            "src/f.SH",
            "#!/bin/sh\nready() { :; }\n",
            &["entry_point", "ready"],
        ),
        ("src/g.QSL", "requirement ready {\n}\n", &["ready"]),
    ];
    for (path, source, names) in CASES {
        let root = tree(&[(path, source)]);
        let extraction = extract_tree(root.path());
        assert!(
            extraction.diagnostics.is_empty(),
            "{path}: {:#?}",
            extraction.diagnostics
        );
        let read = extraction
            .symbols
            .iter()
            .map(|symbol| symbol.qualified_name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(read, names, "{path}");
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-60", "FR-051-AC-85")]
#[test]
fn a_cpp_file_is_read_under_every_extension_and_never_passed_over() {
    const SOURCE: &str = "template <typename T>\nT twice(T value) { return value + value; }\n";
    for extension in CPP_EXTENSIONS {
        let path = format!("src/lamp.{extension}");
        let root = tree(&[(path.as_str(), SOURCE)]);
        let extraction = extract_tree(root.path());
        let read = extraction
            .symbols
            .iter()
            .map(|symbol| {
                (
                    symbol.path.as_str(),
                    symbol.qualified_name.as_str(),
                    symbol.language,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(read, [(path.as_str(), "twice", SourceLanguage::Cpp)]);
        assert!(extraction.diagnostics.is_empty(), "{extension}");
    }
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-9", "FR-051-AC-60")]
#[test]
fn a_fragment_that_does_not_parse_alone_is_reported() {
    for extension in ["inl", "ipp", "tcc", "icc"] {
        let path = format!("src/lamp.{extension}");
        let root = tree(&[
            (path.as_str(), "  int id;\n};\nint after;\n"),
            ("src/fan.cpp", "int fan() { return 1; }\n"),
        ]);
        let extraction = extract_tree(root.path());
        assert_eq!(extraction.diagnostics.len(), 1, "{extension}");
        assert_eq!(extraction.diagnostics[0].path, path);
        assert_eq!(
            extraction.diagnostics[0].severity,
            DiagnosticSeverity::Error
        );
        assert!(extraction
            .symbols
            .iter()
            .any(|symbol| symbol.qualified_name == "fan"));
    }
}

#[trace("FR-051-AC-34", "FR-051-AC-85")]
#[test]
fn a_known_kind_that_is_not_read_is_named() {
    let kinds = [
        "a.bash",
        "b.c++m",
        "c.ccm",
        "d.cppm",
        "e.cxxm",
        "f.ino",
        "g.ixx",
        "h.min.cjs",
        "i.min.js",
        "j.min.mjs",
        "k.pyw",
        "l.BASH",
        "m.bats",
        "n.ksh",
        "o.mpp",
        "p.mxx",
        "q.zsh",
    ];
    let mut files = kinds.map(|path| (path, "text\n")).to_vec();
    files.push(("read.py", "def ready():\n    pass\n"));
    let root = tree(&files);
    let extraction = extract_tree(root.path());
    assert_eq!(named(&extraction), kinds);
    assert_eq!(extraction.diagnostics.len(), kinds.len());
    assert!(extraction
        .symbols
        .iter()
        .all(|symbol| symbol.path == "read.py"));
    // Such a file is no source of an adapter that this build lacks.
    assert!(extraction.unavailable_languages.is_empty());
    for path in kinds {
        assert_eq!(language_of(Path::new(path)), None, "{path}");
    }
}

#[trace("FR-051-AC-85")]
#[test]
fn a_file_of_another_kind_gives_no_diagnostic() {
    let root = tree(&[
        ("README.md", "# Lamp\n"),
        ("LICENSE", "text\n"),
        ("run", "#!/bin/sh\nready() { :; }\n"),
        ("logo.png", "not a picture\n"),
        ("data.json", "{}\n"),
        ("Makefile", "all:\n"),
        ("main.go", "package main\n"),
        ("Main.java", "class Main { }\n"),
        ("page.html", "<script>let a = 1;</script>\n"),
        ("stub.pyi", "def ready() -> None: ...\n"),
        ("notes.js.txt", "text\n"),
        // More than one language uses this one.
        ("table.inc", "text\n"),
    ]);
    let extraction = extract_tree(root.path());
    assert!(
        extraction.diagnostics.is_empty(),
        "{:#?}",
        extraction.diagnostics
    );
    assert!(extraction.symbols.is_empty());
}

#[trace("FR-051-AC-85")]
#[test]
fn a_file_that_the_walk_removes_is_not_named() {
    let root = tree(&[
        (".gitignore", "build/\n"),
        ("build/a.bash", "text\n"),
        (".hidden/b.bash", "text\n"),
        ("vendor/c.bash", "text\n"),
        ("d.bash", "text\n"),
    ]);
    let extraction = extract_tree_scoped(root.path(), &[], &["vendor/**".to_owned()]);
    assert_eq!(named(&extraction), ["d.bash"]);
    assert_eq!(extraction.ignored_source_files, 0);
    assert_eq!(extraction.excluded_source_files, 0);
}

#[cfg(feature = "typescript-symbols")]
mod javascript {
    use super::*;
    use quire_rs::coverage::{compute, CoverageMatrixStatus};
    use quire_rs::symbols::trace::bind;
    use quire_rs::symbols::trace_search::{search, Query};
    use quire_rs::symbols::{extract_file, SymbolKind};
    use quire_rs::{Registry, Spec};

    const EXTENSIONS: [&str; 6] = ["js", "mjs", "cjs", "jsx", "mts", "cts"];

    /// The module form each extension is used for.
    fn source(extension: &str) -> &'static str {
        match extension {
            "cjs" => {
                "#!/usr/bin/env node\n\
                 const { trace } = require('ix-trace-ts');\n\
                 function lamp() { return 1; }\n\
                 it('lights the lamp', () => {\n  trace(\"FR-001-AC-1\");\n});\n\
                 module.exports = { lamp };\n"
            }
            "mts" | "cts" => {
                "import { trace } from 'ix-trace-ts';\n\
                 export function lamp(): number { return 1 as number; }\n\
                 it('lights the lamp', () => {\n  trace(\"FR-001-AC-1\");\n});\n"
            }
            _ => {
                "import { trace } from 'ix-trace-ts';\n\
                 export function lamp() { return <Lamp on={true}>text</Lamp>; }\n\
                 it('lights the lamp', () => {\n  trace(\"FR-001-AC-1\");\n});\n"
            }
        }
    }

    fn registry() -> Registry {
        let module = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/iso-obligations");
        Registry::load_module(&module).expect("coverage registry")
    }

    #[trace("FR-051-AC-86")]
    #[test]
    fn a_javascript_file_gives_its_functions_and_tests() {
        for extension in EXTENSIONS {
            let path = format!("src/lamp.{extension}");
            assert_eq!(
                language_of(Path::new(&path)),
                Some(SourceLanguage::Typescript)
            );
            let extraction = extract_file(&path, SourceLanguage::Typescript, source(extension));
            assert!(
                extraction.diagnostics.is_empty(),
                "{extension}: {:#?}",
                extraction.diagnostics
            );
            let read = extraction
                .symbols
                .iter()
                .map(|symbol| (symbol.qualified_name.as_str(), symbol.kind))
                .collect::<Vec<_>>();
            assert_eq!(
                read,
                [
                    ("src/lamp", SymbolKind::Container),
                    ("lamp", SymbolKind::Function),
                    ("lights the lamp", SymbolKind::TestFunction),
                ],
                "{extension}"
            );
        }
    }

    #[trace("FR-051-AC-86")]
    #[test]
    fn a_tag_in_a_javascript_file_is_found_and_backs_its_criterion() {
        let registry = registry();
        for extension in EXTENSIONS {
            let path = format!("src/lamp.{extension}");
            let root = tree(&[
                (path.as_str(), source(extension)),
                (
                    "spec/FR-001.md",
                    "---\nid: FR-001\ntype: FR\ntitle: Lamp\n---\n\n\
                     ## Acceptance Criteria\n\n\
                     | ID | Criteria | Verification |\n|---|---|---|\n\
                     | FR-001-AC-1 | A test backs this row. | Test (TC-001) |\n\
                     | FR-001-AC-2 | No test backs this row. | Test (TC-002) |\n",
                ),
                (
                    "spec/tests.md",
                    "---\nid: TM-001\ntype: TestMatrix\ntitle: Tests\n---\n\n\
                     ## Test Cases\n\n| ID | Traces To | Type | Status |\n|---|---|---|---|\n\
                     | TC-001 | FR-001-AC-1 | Unit | 🚧 |\n| TC-002 | FR-001-AC-2 | Unit | 🚧 |\n",
                ),
            ]);
            let extraction = extract_tree(&root.path().join("src"));
            let model = registry.traceability().expect("trace model");
            let graph = bind(&extraction, model);

            let found = search(&graph, &extraction, &Query::Id("FR-001-AC-1".into()))
                .expect("every language is available");
            let claims = found
                .verifies
                .iter()
                .map(|claim| claim.symbol.as_str())
                .collect::<Vec<_>>();
            assert_eq!(claims, ["lights the lamp"], "{extension}");

            let spec = Spec::from_path(&root.path().join("spec"));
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
            assert_eq!(status("FR-001-AC-1"), CoverageMatrixStatus::Tagged);
            assert_eq!(status("FR-001-AC-2"), CoverageMatrixStatus::Untagged);
        }
    }

    #[trace("FR-051-AC-85", "FR-051-AC-86")]
    #[test]
    fn a_generated_javascript_file_is_named_and_not_read() {
        let at_limit = format!("function a() {{}} /*{}*/", "x".repeat(50_000 - 20));
        assert_eq!(at_limit.len(), 50_000);
        let over_limit = format!("{at_limit} ");
        let many_lines = "function c() {}\n".repeat(4_000);
        let root = tree(&[
            ("bundle.js", over_limit.as_str()),
            ("hand.js", at_limit.as_str()),
            ("lib.min.js", "function b(){}\n"),
            // The limit is on one line, not on the file.
            ("long.mjs", many_lines.as_str()),
            // TypeScript is not a bundle format.
            ("table.ts", over_limit.as_str()),
        ]);
        let extraction = extract_tree(root.path());
        assert_eq!(named(&extraction), ["bundle.js", "lib.min.js"]);
        let causes = extraction
            .diagnostics
            .iter()
            .map(|diagnostic| &diagnostic.reason);
        let [long_line, minified] = causes.collect::<Vec<_>>()[..] else {
            panic!("two causes");
        };
        // The line can be data in a test, and then there is no other source.
        assert!(long_line.contains("has a line longer than 50,000 bytes"));
        assert!(!long_line.contains("the source it was made from"));
        assert!(minified.contains("is generated JavaScript"));
        for path in ["hand.js", "long.mjs", "table.ts"] {
            assert!(
                extraction.symbols.iter().any(|symbol| symbol.path == path),
                "{path}"
            );
        }
    }

    #[trace("FR-051-AC-86")]
    #[test]
    fn a_member_assignment_yields_no_symbol() {
        let extraction = extract_file(
            "src/lamp.cjs",
            SourceLanguage::Typescript,
            "exports.run = function () {};\nfunction stop() {}\n",
        );
        let functions = extraction
            .symbols
            .iter()
            .filter(|symbol| symbol.kind == SymbolKind::Function)
            .map(|symbol| symbol.qualified_name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(functions, ["stop"]);
    }
}
