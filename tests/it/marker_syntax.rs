//! FR-051-AC-76 to AC-79: a trace marker binds only where the language makes it a
//! marker of the test. The same text in a comment, a string or data binds nothing.

use std::collections::BTreeSet;

use ix_trace_rs::trace;
use quire_rs::symbols::trace::{bind, SymbolGraph};
use quire_rs::symbols::{extract_file, language_of};
use quire_rs::{Registry, Spec};
use serde_json::{json, Value};

const REASON: &str = "trace-id-outside-marker";

/// The forms the process module declares: quoted ids only.
fn quoted_forms() -> Vec<Value> {
    vec![
        form(
            "rust-trace-attribute",
            "rust",
            r##"#\[trace\(((?:\s*"[^"]*"\s*,?)+)\)\]"##,
        ),
        form(
            "pytest-trace-marker",
            "python",
            r#"@pytest\.mark\.trace\(((?:\s*"[^"]*"\s*,?)+)\)"#,
        ),
        form(
            "ts-trace-helper",
            "typescript",
            r#"\btrace\(((?:\s*"[^"]*"\s*,?)+)\)"#,
        ),
    ]
}

/// Forms that take any argument text.
fn open_forms() -> Vec<Value> {
    vec![
        form("rust", "rust", r"#\[trace\(([^)]*)\)\]"),
        form("python", "python", r"@pytest\.mark\.trace\(([^)]*)\)"),
        form("typescript", "typescript", r"\btrace\(([^)]*)\)"),
    ]
}

/// Forms that declare a comment as the marker, by its opener.
fn comment_forms() -> Vec<Value> {
    vec![
        form("rust-line", "rust", r"//[/!]?\s*Trace:\s*([^\n]+)"),
        form("rust-block", "rust", r"(?m)^\s*\*\s*Trace:\s*([^\n]+)$"),
        form("python-line", "python", r"#\s*trace:\s*([^\n]+)"),
        form("ts-line", "typescript", r"//\s*Trace:\s*([^\n]+)"),
    ]
}

fn form(name: &str, language: &str, pattern: &str) -> Value {
    json!({ "name": name, "language": language, "pattern": pattern, "template": "MARK({ids})" })
}

fn registry(markers: Vec<Value>) -> Registry {
    let dir = tempfile::tempdir().unwrap();
    let manifest = json!({
        "name": "marker-syntax-fixture", "version": "0.1.0",
        "artifact_types": [{ "name": "FR" }],
        "traceability": {
            "trace_targets": [{
                "name": "acceptance-criterion", "archetype": "FR",
                "section": "Acceptance Criteria", "id_column": "ID",
            }],
            "trace_tags": { "markers": markers },
        }
    });
    std::fs::write(dir.path().join("manifest.yaml"), manifest.to_string()).unwrap();
    let registry = Registry::load_module(dir.path()).unwrap();
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

fn graph(markers: Vec<Value>, path: &str, source: &str) -> SymbolGraph {
    let language = language_of(std::path::Path::new(path)).unwrap();
    let extraction = extract_file(path, language, source);
    assert!(
        extraction.diagnostics.is_empty(),
        "{path}: {:?}\n{source}",
        extraction.diagnostics
    );
    bind(&extraction, registry(markers).traceability().unwrap())
}

fn claims(graph: &SymbolGraph) -> Vec<(&str, &str)> {
    let mut claims: Vec<(&str, &str)> = graph
        .verifies
        .iter()
        .map(|v| (v.symbol.as_str(), v.trace_id.as_str()))
        .collect();
    claims.sort_unstable();
    claims
}

type Case<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

/// Every case is judged before the test fails, so one run names all of them.
fn assert_claims(markers: fn() -> Vec<Value>, path: &str, cases: &[Case]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(label, source, expected)| {
            let graph = graph(markers(), path, source);
            let found = claims(&graph);
            (found != *expected).then(|| format!("{label}: {found:?}, expected {expected:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{path}:\n{}", wrong.join("\n"));
}

#[trace("FR-051-AC-76")]
#[test]
fn rust_marker_text_outside_an_attribute_of_the_test_binds_nothing() {
    let cases: &[Case] = &[
        (
            "commented out above",
            "// #[trace(\"FR-001-AC-1\")]\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "commented out without a space",
            "//#[trace(\"FR-001-AC-1\")]\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "block comment",
            "/* #[trace(\"FR-001-AC-1\")] */\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "block comment over lines",
            "/*\n#[trace(\"FR-001-AC-1\")]\n*/\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "doc comment",
            "/// `#[trace(\"FR-001-AC-1\")]`\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "comment in the body",
            "#[test]\nfn t() {\n    // #[trace(\"FR-001-AC-1\")]\n}\n",
            &[],
        ),
        (
            "raw string",
            "#[test]\nfn t() { let _ = r##\"#[trace(\"FR-001-AC-1\")]\"##; }\n",
            &[],
        ),
        (
            "raw string at column zero",
            "#[test]\nfn t() {\n    let _ = r#\"\n#[trace(\"FR-001-AC-1\")]\n\"#;\n}\n",
            &[],
        ),
        (
            "doc attribute",
            "#[doc = r##\"#[trace(\"FR-001-AC-1\")]\"##]\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "argument of another attribute",
            "#[should_panic(expected = r##\"#[trace(\"FR-001-AC-1\")]\"##)]\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "macro body",
            "#[test]\nfn t() {\n    data! { #[trace(\"FR-001-AC-1\")] fn x() {} }\n}\n",
            &[],
        ),
        (
            "nested helper",
            "#[test]\nfn t() {\n    #[trace(\"FR-001-AC-1\")]\n    fn helper() {}\n}\n",
            &[],
        ),
        (
            "statement in the body",
            "#[test]\nfn t() {\n    #[trace(\"FR-001-AC-1\")]\n    let _x = 1;\n}\n",
            &[],
        ),
        (
            "neighbour on the same line",
            "#[test] fn a() {} #[trace(\"FR-001-AC-1\")] #[test] fn b() {}\n",
            &[("b", "FR-001-AC-1")],
        ),
        (
            "commented out in proptest",
            "proptest! {\n    // #[trace(\"FR-001-AC-1\")]\n    #[test]\n    fn t(x in 0..9) { let _ = r##\"#[trace(\"FR-001-AC-2\")]\"##; }\n}\n",
            &[],
        ),
        (
            "around a fuzz target",
            "#![no_main]\n// #[trace(\"FR-001-AC-1\")]\n#[trace(\"FR-001-AC-2\")]\nfn helper() {}\nfuzz_target!(|data: &[u8]| {\n    #[trace(\"FR-001-AC-3\")]\n    fn inner() {}\n    let _ = r##\"#[trace(\"FR-001-AC-4\")]\"##;\n});\n",
            &[],
        ),
    ];
    assert_claims(quoted_forms, "tests/a.rs", cases);
    assert_claims(open_forms, "tests/a.rs", cases);
}

#[trace("FR-051-AC-76")]
#[test]
fn python_marker_text_outside_a_decorator_of_the_test_binds_nothing() {
    let cases: &[Case] = &[
        (
            "commented out above",
            "# @pytest.mark.trace(\"FR-001-AC-1\")\ndef test_t():\n    pass\n",
            &[],
        ),
        (
            "commented out between decorators",
            "@pytest.mark.slow\n# @pytest.mark.trace(\"FR-001-AC-1\")\n@pytest.mark.x\ndef test_t():\n    pass\n",
            &[],
        ),
        (
            "comment behind a decorator",
            "@pytest.mark.slow  # @pytest.mark.trace(\"FR-001-AC-1\")\ndef test_t():\n    pass\n",
            &[],
        ),
        (
            "comment in the body",
            "def test_t():\n    # @pytest.mark.trace(\"FR-001-AC-1\")\n    pass\n",
            &[],
        ),
        (
            "docstring",
            "def test_t():\n    \"\"\"@pytest.mark.trace(\"FR-001-AC-1\")\"\"\"\n",
            &[],
        ),
        (
            "string",
            "def test_t():\n    s = '@pytest.mark.trace(\"FR-001-AC-1\")'\n",
            &[],
        ),
        (
            "parametrised over marker text",
            "@pytest.mark.parametrize(\"s\", ['@pytest.mark.trace(\"FR-001-AC-1\")'])\ndef test_t(s):\n    pass\n",
            &[],
        ),
        (
            "nested helper",
            "def test_t():\n    @pytest.mark.trace(\"FR-001-AC-1\")\n    def helper():\n        pass\n",
            &[],
        ),
    ];
    assert_claims(quoted_forms, "tests/test_a.py", cases);
    assert_claims(open_forms, "tests/test_a.py", cases);
}

#[trace("FR-051-AC-76")]
#[test]
fn typescript_marker_text_outside_a_call_of_the_test_binds_nothing() {
    let cases: &[Case] = &[
        (
            "commented out above",
            "// trace(\"FR-001-AC-1\")\nit(\"t\", () => {});\n",
            &[],
        ),
        (
            "doc comment above",
            "/** trace(\"FR-001-AC-1\") */\nit(\"t\", () => {});\n",
            &[],
        ),
        (
            "comment in the body",
            "it(\"t\", () => {\n  // trace(\"FR-001-AC-1\")\n  /* trace(\"FR-001-AC-2\") */\n});\n",
            &[],
        ),
        (
            "string",
            "it(\"t\", () => { const s = 'trace(\"FR-001-AC-1\")'; });\n",
            &[],
        ),
        (
            "template literal",
            "it(\"t\", () => { const s = `\ntrace(\"FR-001-AC-1\")\n`; });\n",
            &[],
        ),
        (
            "regular expression",
            "it(\"t\", () => { const s = /trace(\"FR-001-AC-1\")/; });\n",
            &[],
        ),
        (
            "title",
            "it('trace(\"FR-001-AC-1\")', () => {});\n",
            &[],
        ),
        (
            "member of a value",
            "import debug from \"debug\";\nit(\"t\", () => { debug.trace(\"FR-001-AC-1\"); console.trace(\"FR-001-AC-2\"); this.trace(\"FR-001-AC-3\"); });\n",
            &[],
        ),
        (
            "nested helper",
            "it(\"t\", () => {\n  const helper = () => { trace(\"FR-001-AC-1\"); };\n  function other() { trace(\"FR-001-AC-2\"); }\n  class C { m() { trace(\"FR-001-AC-3\"); } }\n});\n",
            &[],
        ),
        (
            "neighbours on the same line",
            "it(\"a\", () => {}); it(\"b\", () => { trace(\"FR-001-AC-1\"); }); trace(\"FR-001-AC-2\");\n",
            &[("b", "FR-001-AC-1")],
        ),
        (
            "suite header",
            "describe(\"s\", () => {\n  trace(\"FR-001-AC-1\");\n  it(\"t\", () => {});\n});\n",
            &[],
        ),
    ];
    assert_claims(quoted_forms, "tests/a.test.ts", cases);
    assert_claims(quoted_forms, "tests/a.test.tsx", cases);
    assert_claims(open_forms, "tests/a.test.ts", cases);
}

#[trace("FR-051-AC-77")]
#[test]
fn every_written_form_of_a_rust_marker_binds() {
    let cases: &[Case] = &[
        (
            "several ids over lines",
            "#[trace(\n    \"FR-001-AC-1\",\n    \"FR-001-AC-2\",\n)]\n#[test]\nfn t() {}\n",
            &[("t", "FR-001-AC-1"), ("t", "FR-001-AC-2")],
        ),
        (
            "a comment between the arguments",
            "#[trace(\n    \"FR-001-AC-1\", // the \"FR-001-AC-8\" twin\n    /* \"FR-001-AC-9\", */\n    \"FR-001-AC-2\"\n)]\n#[test]\nfn t() {}\n",
            &[("t", "FR-001-AC-1"), ("t", "FR-001-AC-2")],
        ),
        (
            "between other attributes",
            "#[cfg_attr(miri, ignore)]\n#[trace(\"FR-001-AC-1\")]\n#[test]\n#[trace(\"FR-001-AC-2\")]\n#[ignore = \"slow\"]\nfn t() {}\n",
            &[("t", "FR-001-AC-1"), ("t", "FR-001-AC-2")],
        ),
        (
            "over a multi-line attribute, a comment and a doc comment",
            "#[trace(\"FR-001-AC-1\")]\n// note\n/// doc\n#[cfg_attr(\n    all(unix, miri),\n    ignore\n)]\n#[test]\nfn t() {}\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "over a blank line",
            "#[trace(\"FR-001-AC-1\")]\n\n#[test]\nfn t() {}\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "on the line of the function",
            "mod m { #[trace(\"FR-001-AC-1\")] #[test] fn t() {} }\n",
            &[("m::t", "FR-001-AC-1")],
        ),
        (
            "async, kani and bench",
            "#[trace(\"FR-001-AC-1\")]\n#[tokio::test]\nasync fn a() {}\n#[cfg_attr(kani, kani::proof)]\n#[trace(\"FR-001-AC-2\")]\nfn b() {}\n#[trace(\"FR-001-AC-3\")]\nfn c(x: &mut Criterion) {}\ncriterion_group!(benches, c);\n",
            &[("a", "FR-001-AC-1"), ("b", "FR-001-AC-2"), ("c", "FR-001-AC-3")],
        ),
        (
            "in proptest",
            "proptest! {\n    #![proptest_config(c())]\n    #[trace(\"FR-001-AC-1\")]\n    // note\n    #[trace(\n        \"FR-001-AC-2\", // \"FR-001-AC-9\"\n        \"FR-001-AC-3\"\n    )]\n    #[test]\n    fn t(x in 0..9) {}\n    #[test]\n    #[trace(\"FR-001-AC-4\")]\n    fn u(x in 0..9) {}\n}\n",
            &[
                ("t", "FR-001-AC-1"),
                ("t", "FR-001-AC-2"),
                ("t", "FR-001-AC-3"),
                ("u", "FR-001-AC-4"),
            ],
        ),
        (
            "on a fuzz target",
            "#![no_main]\n#[trace(\"FR-001-AC-1\")]\nuse libfuzzer_sys::fuzz_target;\n#[trace(\"FR-001-AC-2\")]\nfn helper() {}\n#[trace(\"FR-001-AC-3\")]\nfuzz_target!(|data: &[u8]| {});\n",
            &[("fuzz_target", "FR-001-AC-1"), ("fuzz_target", "FR-001-AC-3")],
        ),
    ];
    assert_claims(quoted_forms, "tests/a.rs", cases);
    assert_claims(open_forms, "tests/a.rs", cases);
}

#[trace("FR-051-AC-77")]
#[test]
fn every_written_form_of_a_python_marker_binds() {
    let cases: &[Case] = &[
        (
            "wrapped, with a comment between the arguments",
            "@pytest.mark.trace(\n    \"FR-001-AC-1\",  # not \"FR-001-AC-9\"\n    \"FR-001-AC-2\",\n)\ndef test_t():\n    pass\n",
            &[("test_t", "FR-001-AC-1"), ("test_t", "FR-001-AC-2")],
        ),
        (
            "stacked with parametrize",
            "@pytest.mark.trace(\"FR-001-AC-1\")  # note\n@pytest.mark.parametrize(\n    \"v\", [1, 2]\n)\n# note\n@pytest.mark.trace(\"FR-001-AC-2\")\nasync def test_t(v):\n    pass\n",
            &[("test_t", "FR-001-AC-1"), ("test_t", "FR-001-AC-2")],
        ),
        (
            "method",
            "class TestC:\n    @pytest.mark.trace(\"FR-001-AC-1\")\n    def test_m(self): pass\n",
            &[("TestC.test_m", "FR-001-AC-1")],
        ),
    ];
    assert_claims(quoted_forms, "tests/test_a.py", cases);
    assert_claims(open_forms, "tests/test_a.py", cases);
}

#[trace("FR-051-AC-77")]
#[test]
fn every_written_form_of_a_typescript_marker_binds() {
    let cases: &[Case] = &[
        (
            "in the body, over lines",
            "it(\"t\", async () => {\n  trace(\n    \"FR-001-AC-1\", // not \"FR-001-AC-9\"\n    \"FR-001-AC-2\",\n  );\n  await check();\n  trace(\"FR-001-AC-3\");\n});\n",
            &[("t", "FR-001-AC-1"), ("t", "FR-001-AC-2"), ("t", "FR-001-AC-3")],
        ),
        (
            "each, skip and await",
            "describe(\"s\", () => {\n  it.each([1, 2])(\"a\", (v) => { trace(\"FR-001-AC-1\"); });\n  it.skip(\"b\", function () { trace(\"FR-001-AC-2\"); });\n});\nawait it(\"c\", () => { trace(\"FR-001-AC-3\"); });\n",
            &[("a", "FR-001-AC-1"), ("b", "FR-001-AC-2"), ("c", "FR-001-AC-3")],
        ),
        (
            "after a return",
            "it(\"t\", () => { return; trace(\"FR-001-AC-1\"); });\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "in a callback of the body",
            "it(\"t\", () => { run(() => { trace(\"FR-001-AC-1\"); }); });\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "in the arguments",
            "it(\"a\", { meta: trace(\"FR-001-AC-1\") }, () => {});\nit(\"b\", trace(\"FR-001-AC-2\")(() => {}));\n",
            &[("a", "FR-001-AC-1"), ("b", "FR-001-AC-2")],
        ),
        (
            "around the registration",
            "trace(\"FR-001-AC-1\")(it(\"a\", () => {}));\ntrace(\"FR-001-AC-2\")(\n  trace(\"FR-001-AC-3\")(it(\"b\", () => {})),\n);\n",
            &[("a", "FR-001-AC-1"), ("b", "FR-001-AC-2"), ("b", "FR-001-AC-3")],
        ),
        (
            "through a module import",
            "import * as ix from \"@agent-ix/ix-trace-ts/vitest\";\nimport old = require(\"@agent-ix/ix-trace-ts\");\nit(\"t\", () => { ix.trace(\"FR-001-AC-1\"); old.trace(\"FR-001-AC-2\"); });\n",
            &[("t", "FR-001-AC-1"), ("t", "FR-001-AC-2")],
        ),
    ];
    assert_claims(quoted_forms, "tests/a.test.ts", cases);
    assert_claims(quoted_forms, "tests/a.test.tsx", cases);
    assert_claims(open_forms, "tests/a.test.ts", cases);
}

#[trace("FR-051-AC-78")]
#[test]
fn a_form_for_a_comment_binds_from_the_annotation_block_alone() {
    assert_claims(
        comment_forms,
        "tests/a.rs",
        &[
            (
                "above the test",
                "// Trace: FR-001-AC-1, FR-001-AC-2\n#[test]\n/// Trace: FR-001-AC-3\nfn t() {}\n",
                &[
                    ("t", "FR-001-AC-1"),
                    ("t", "FR-001-AC-2"),
                    ("t", "FR-001-AC-3"),
                ],
            ),
            (
                "in a block comment",
                "/**\n * What it checks.\n * Trace: FR-001-AC-1\n */\n#[test]\nfn t() {}\n",
                &[("t", "FR-001-AC-1")],
            ),
            (
                "in proptest",
                "proptest! {\n    // Trace: FR-001-AC-1\n    #[test]\n    fn t(x in 0..9) {}\n}\n",
                &[("t", "FR-001-AC-1")],
            ),
            (
                "over a fuzz target",
                "//! Trace: FR-001-AC-1\n#![no_main]\n\n// Trace: FR-001-AC-2\nfn helper() {}\n// Trace: FR-001-AC-3\nfuzz_target!(|data: &[u8]| {\n    // Trace: FR-001-AC-4\n});\n",
                &[("fuzz_target", "FR-001-AC-1"), ("fuzz_target", "FR-001-AC-3")],
            ),
            (
                "elsewhere",
                "#[test]\nfn t() {\n    // Trace: FR-001-AC-1\n    let _ = \"// Trace: FR-001-AC-2\";\n}\n#[doc = \"// Trace: FR-001-AC-3\"]\n#[test]\nfn u() {}\n// about // Trace: FR-001-AC-4\n#[test]\nfn v() {}\n",
                &[],
            ),
        ],
    );
    assert_claims(
        comment_forms,
        "tests/test_a.py",
        &[
            (
                "above and between decorators",
                "# trace: FR-001-AC-1\n@pytest.mark.slow\n# trace: FR-001-AC-2\n@pytest.mark.x\ndef test_t():\n    pass\n",
                &[("test_t", "FR-001-AC-1"), ("test_t", "FR-001-AC-2")],
            ),
            (
                "elsewhere",
                "def test_t():\n    \"\"\"# trace: FR-001-AC-1\"\"\"\n    # trace: FR-001-AC-2\n    s = \"# trace: FR-001-AC-3\"\n",
                &[],
            ),
        ],
    );
    assert_claims(
        comment_forms,
        "tests/a.test.ts",
        &[
            (
                "above the registration",
                "// Trace: FR-001-AC-1\nit(\"t\", () => {});\n",
                &[("t", "FR-001-AC-1")],
            ),
            (
                "elsewhere",
                "it(\"t\", () => {\n  // Trace: FR-001-AC-1\n  const s = \"// Trace: FR-001-AC-2\";\n});\n",
                &[],
            ),
        ],
    );
}

#[trace("FR-051-AC-79")]
#[test]
fn the_advisory_and_the_binding_agree_on_every_comment() {
    let advised = |graph: &SymbolGraph| -> Vec<(usize, String)> {
        graph
            .outside_marker
            .iter()
            .map(|found| (found.line, found.trace_id.clone()))
            .collect()
    };
    for (path, commented, marker) in [
        (
            "tests/a.rs",
            "// #[trace(\"FR-001-AC-1\")]\n// Trace: FR-001-AC-2\n#[test]\nfn t() {}\n",
            "rust",
        ),
        (
            "tests/test_a.py",
            "# @pytest.mark.trace(\"FR-001-AC-1\")\n# trace: FR-001-AC-2\ndef test_t():\n    pass\n",
            "python",
        ),
        (
            "tests/a.test.ts",
            "// trace(\"FR-001-AC-1\")\n// Trace: FR-001-AC-2\nit(\"t\", () => {});\n",
            "typescript",
        ),
        (
            "tests/b.test.ts",
            "const quote = /\"/;\n// trace(\"FR-001-AC-1\")\nit(\"t\", () => {});\n",
            "a quote in a regular expression",
        ),
    ] {
        let code = graph(quoted_forms(), path, commented);
        assert!(claims(&code).is_empty(), "{marker}: {:?}", code.verifies);
        let expected: Vec<(usize, String)> = commented
            .lines()
            .enumerate()
            .filter_map(|(index, line)| {
                let at = line.find("FR-001-AC-")?;
                Some((index + 1, line[at..at + 11].to_string()))
            })
            .collect();
        assert_eq!(advised(&code), expected, "{marker}");
    }

    let mut both = comment_forms();
    both.extend(quoted_forms());
    let mixed = graph(
        both,
        "tests/a.rs",
        "/**\n * Trace: FR-001-AC-1\n */\n/* TC-7 */ // Trace: FR-001-AC-2\n// about FR-001-AC-2\n#[test]\nfn t() {}\n",
    );
    assert_eq!(
        advised(&mixed),
        [(4, "TC-7".to_string()), (5, "FR-001-AC-2".to_string())],
        "{:?}",
        mixed.verifies
    );
}

/// PLAT-2733: the trace attribute written with its path.
#[trace("FR-051-AC-82")]
#[test]
fn a_path_qualified_trace_attribute_binds() {
    let cases: &[Case] = &[
        (
            "crate path",
            "#[ix_trace_rs::trace(\"FR-001-AC-1\")]\n#[test]\nfn t() {}\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "leading colons, wrapped",
            "#[test]\n#[::ix_trace_rs::trace(\n    \"FR-001-AC-1\",\n    \"FR-001-AC-2\",\n)]\nfn t() {}\n",
            &[("t", "FR-001-AC-1"), ("t", "FR-001-AC-2")],
        ),
        (
            "another last segment",
            "#[ix_trace_rs::traced(\"FR-001-AC-1\")]\n#[test]\nfn t() {}\n",
            &[],
        ),
    ];
    assert_claims(quoted_forms, "tests/a.rs", cases);
    let spelled: fn() -> Vec<Value> =
        || vec![form("path", "rust", r"#\[ix_trace_rs::trace\(([^)]*)\)\]")];
    assert_claims(spelled, "tests/a.rs", &cases[..1]);
}

/// FR-051-AC-27: a function under `#[rstest]` or `#[wasm_bindgen_test]` is a
/// test, so its marker binds.
#[trace("FR-051-AC-27", "FR-051-AC-77")]
#[test]
fn a_marker_binds_on_an_rstest_and_on_a_wasm_bindgen_test() {
    let cases: &[Case] = &[
        (
            "rstest",
            "#[trace(\"FR-001-AC-1\")]\n#[rstest]\nfn t() {}\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "rstest with its path",
            "#[rstest::rstest]\n#[trace(\"FR-001-AC-1\")]\nfn t() {}\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "wasm_bindgen_test",
            "#[wasm_bindgen_test]\n#[trace(\"FR-001-AC-1\")]\nfn t() {}\n",
            &[("t", "FR-001-AC-1")],
        ),
    ];
    assert_claims(quoted_forms, "tests/a.rs", cases);
}

/// Comment forms that name no opener in the pattern and write it in the
/// template, as a module declares them.
fn templated_forms() -> Vec<Value> {
    let templated = |name: &str, language: &str, pattern: &str, template: &str| json!({ "name": name, "language": language, "pattern": pattern, "template": template });
    vec![
        templated(
            "rust-line",
            "rust",
            r"Trace:\s*([A-Z0-9-]+(?:\s*,\s*[A-Z0-9-]+)*)",
            "/// Trace: {ids}",
        ),
        templated(
            "python-line",
            "python",
            r"trace:\s*([A-Z0-9-]+)",
            "# trace: {ids}",
        ),
    ]
}

#[trace("FR-051-AC-78")]
#[test]
fn a_form_whose_template_writes_the_opener_binds_from_that_comment() {
    let one: &[(&str, &str)] = &[("t", "FR-001-AC-1")];
    let cases: &[Case] = &[
        (
            "its own template",
            "/// Trace: FR-001-AC-1\n#[test]\nfn t() {}\n",
            one,
        ),
        (
            "line comment",
            "// Trace: FR-001-AC-1\n#[test]\nfn t() {}\n",
            one,
        ),
        (
            "inner doc opener",
            "//! Trace: FR-001-AC-1\n#[test]\nfn t() {}\n",
            one,
        ),
        (
            "block line",
            "/**\n * Trace: FR-001-AC-1\n */\n#[test]\nfn t() {}\n",
            one,
        ),
        (
            "block line without a star",
            "/*\n  Trace: FR-001-AC-1\n*/\n#[test]\nfn t() {}\n",
            one,
        ),
        (
            "one-line block",
            "/* Trace: FR-001-AC-1 */\n#[test]\nfn t() {}\n",
            one,
        ),
        (
            "commented out",
            "// /// Trace: FR-001-AC-1\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "in a sentence",
            "/// about Trace: FR-001-AC-1\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "in the body",
            "#[test]\nfn t() {\n    // Trace: FR-001-AC-1\n}\n",
            &[],
        ),
        (
            "in a string",
            "#[doc = \"Trace: FR-001-AC-1\"]\n#[test]\nfn t() {}\n",
            &[],
        ),
    ];
    assert_claims(templated_forms, "tests/a.rs", cases);
    let cases: &[Case] = &[
        (
            "its own template",
            "# trace: FR-001-AC-1\ndef test_t():\n    pass\n",
            &[("test_t", "FR-001-AC-1")],
        ),
        (
            "commented out",
            "# # trace: FR-001-AC-1\ndef test_t():\n    pass\n",
            &[],
        ),
    ];
    assert_claims(templated_forms, "tests/test_a.py", cases);
}

/// A test removed by a block comment leaves no tag behind for the next one.
#[trace("FR-051-AC-78", "FR-051-AC-79")]
#[test]
fn a_tag_commented_out_by_a_block_comment_binds_nothing() {
    let cases: &[Case] = &[
        (
            "doc comment in a block",
            "/*\n/// Trace: FR-001-AC-1\n#[test]\nfn removed() {}\n*/\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "line comment in a block",
            "/*\n    // Trace: FR-001-AC-1\n*/\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "block comment in a block",
            "/*\n/* Trace: FR-001-AC-1 */\n*/\n#[test]\nfn t() {}\n",
            &[],
        ),
        (
            "on the opening line",
            "/* // Trace: FR-001-AC-1\n*/\n#[test]\nfn t() {}\n",
            &[],
        ),
    ];
    let slashes: fn() -> Vec<Value> = || vec![form("rust-line", "rust", r"//\s*Trace:\s*(.+)")];
    assert_claims(templated_forms, "tests/a.rs", cases);
    assert_claims(slashes, "tests/a.rs", cases);
    // The advisory names the tag that no longer binds.
    for (label, source, _) in &cases[..2] {
        let graph = graph(templated_forms(), "tests/a.rs", source);
        let advised: Vec<&str> = graph
            .outside_marker
            .iter()
            .map(|found| found.trace_id.as_str())
            .collect();
        assert_eq!(advised, ["FR-001-AC-1"], "{label}");
    }
}

/// The example of AC-78, as written there.
#[trace("FR-051-AC-78")]
#[test]
fn the_slashes_of_a_doc_comment_belong_to_the_opener() {
    let forms: fn() -> Vec<Value> = || vec![form("rust-line", "rust", r"//\s*Trace:\s*(.+)")];
    let cases: &[Case] = &[
        (
            "doc comment",
            "/// Trace: FR-001-AC-1\n#[test]\nfn t() {}\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "line comment",
            "// Trace: FR-001-AC-1\n#[test]\nfn t() {}\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "commented out",
            "// // Trace: FR-001-AC-1\n#[test]\nfn t() {}\n",
            &[],
        ),
    ];
    assert_claims(forms, "tests/a.rs", cases);
}

#[trace("FR-051-AC-77", "FR-051-AC-78")]
#[test]
fn a_fuzz_target_takes_the_markers_of_the_function_it_calls() {
    let one: &[(&str, &str)] = &[("fuzz_target", "FR-001-AC-1")];
    let cases: &[Case] = &[
        ("helper", "#![no_main]\n\n#[trace(\"FR-001-AC-1\")]\nfn helper(d: &[u8]) {}\n\nfuzz_target!(|data: &[u8]| helper(data));\n", one),
        ("helper in a block", "#[trace(\"FR-001-AC-1\")]\nfn helper(d: &[u8]) {}\nfuzz_target!(|data: &[u8]| {\n    helper(data);\n});\n", one),
        ("helper below the target", "fuzz_target!(|data: &[u8]| helper(data));\n#[trace(\"FR-001-AC-1\")]\nfn helper(d: &[u8]) {}\n", one),
        ("not called", "#[trace(\"FR-001-AC-1\")]\nfn helper(d: &[u8]) {}\nfuzz_target!(|data: &[u8]| other(data));\n", &[]),
        ("a method of that name", "#[trace(\"FR-001-AC-1\")]\nfn helper(d: &[u8]) {}\nfuzz_target!(|data: &[u8]| data.helper(1));\n", &[]),
        ("a path ending in that name", "#[trace(\"FR-001-AC-1\")]\nfn helper(d: &[u8]) {}\nfuzz_target!(|data: &[u8]| other::helper(data));\n", &[]),
        ("a test", "#[test]\n#[trace(\"FR-001-AC-1\")]\nfn helper() {}\nfuzz_target!(|data: &[u8]| helper());\n", &[("helper", "FR-001-AC-1")]),
    ];
    assert_claims(quoted_forms, "tests/a.rs", cases);
    let cases: &[Case] = &[(
        "comment on the helper",
        "/// Trace: FR-001-AC-1\nfn helper(d: &[u8]) {}\nfuzz_target!(|data: &[u8]| helper(data));\n",
        one,
    )];
    assert_claims(templated_forms, "tests/a.rs", cases);
}

#[trace("FR-051-AC-77")]
#[test]
fn a_typescript_wrapper_around_a_call_that_registers_nothing_binds() {
    let cases: &[Case] = &[
        (
            "argument",
            "it(\"a\", trace(\"FR-001-AC-1\")(waitFor(run)));\n",
            &[("a", "FR-001-AC-1")],
        ),
        (
            "body",
            "it(\"a\", async () => { await trace(\"FR-001-AC-1\")(load()); });\n",
            &[("a", "FR-001-AC-1")],
        ),
        (
            "around a registration",
            "test(\"o\", async () => { await trace(\"FR-001-AC-1\")(test(\"s\", () => {})); });\n",
            &[("s", "FR-001-AC-1")],
        ),
    ];
    assert_claims(quoted_forms, "tests/a.test.ts", cases);
}

#[trace("FR-051-AC-76", "FR-051-AC-77")]
#[test]
fn a_typescript_call_in_a_nested_declaration_binds_nothing() {
    let cases: &[Case] = &[
        (
            "function expression",
            "it(\"a\", () => { const h = function () { trace(\"FR-001-AC-1\"); }; });\n",
            &[],
        ),
        (
            "bare arrow",
            "it(\"a\", () => { const h = x => { trace(\"FR-001-AC-1\"); }; });\n",
            &[],
        ),
        (
            "generator",
            "it(\"a\", () => { function* h() { trace(\"FR-001-AC-1\"); } });\n",
            &[],
        ),
        (
            "class expression",
            "it(\"a\", () => { const C = class { m() { trace(\"FR-001-AC-1\"); } }; });\n",
            &[],
        ),
        (
            "assigned later",
            "it(\"a\", () => { let h; h = () => { trace(\"FR-001-AC-1\"); }; });\n",
            &[],
        ),
        (
            "object property",
            "it(\"a\", () => { run({ m: () => { trace(\"FR-001-AC-1\"); } }); });\n",
            &[],
        ),
        (
            "constructor of an unnamed class",
            "it(\"a\", () => { new (class { constructor() { trace(\"FR-001-AC-1\"); } })(); });\n",
            &[],
        ),
        (
            "default of a parameter",
            "it(\"a\", () => { run((h = () => trace(\"FR-001-AC-1\")) => 1); });\n",
            &[],
        ),
        (
            "in parentheses",
            "it(\"a\", () => { const h = (() => { trace(\"FR-001-AC-1\"); }); });\n",
            &[],
        ),
        (
            "cast",
            "it(\"a\", () => { const h = (() => { trace(\"FR-001-AC-1\"); }) as unknown as Handler; });\n",
            &[],
        ),
        (
            "satisfies",
            "it(\"a\", () => { const h = (() => { trace(\"FR-001-AC-1\"); }) satisfies Handler; });\n",
            &[],
        ),
        (
            "non-null",
            "it(\"a\", () => { const h = (() => { trace(\"FR-001-AC-1\"); })!; });\n",
            &[],
        ),
        (
            "type assertion",
            "it(\"a\", () => { const h = <Handler>(() => { trace(\"FR-001-AC-1\"); }); });\n",
            &[],
        ),
        (
            "wrapped class",
            "it(\"a\", () => { const h = (class { m() { trace(\"FR-001-AC-1\"); } }) as Handler; });\n",
            &[],
        ),
        (
            "callback",
            "it(\"a\", () => { run(() => trace(\"FR-001-AC-1\")); });\n",
            &[("a", "FR-001-AC-1")],
        ),
    ];
    assert_claims(quoted_forms, "tests/a.test.ts", cases);
}

/// The reported defect end to end: the coverage report over a tree.
#[trace("FR-051-AC-76", "FR-051-AC-77", "FR-051-AC-79")]
#[test]
fn a_commented_out_or_quoted_marker_backs_no_criterion() {
    let dir = tempfile::tempdir().unwrap();
    let spec = dir.path().join("spec");
    let tests = dir.path().join("tests");
    std::fs::create_dir_all(&spec).unwrap();
    std::fs::create_dir_all(&tests).unwrap();
    let rows: String = (1..=9)
        .map(|n| format!("| FR-001-AC-{n} | The system shall do thing {n}. | Test |\n"))
        .collect();
    std::fs::write(
        spec.join("FR-001.md"),
        format!("---\nid: FR-001\ntitle: Thing\ntype: FR\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|---|---|---|\n{rows}"),
    )
    .unwrap();
    for (name, source) in [
        (
            "a.rs",
            "// #[trace(\"FR-001-AC-1\")]\n#[test]\nfn commented() {}\n#[test]\nfn quoted() { let _ = r##\"#[trace(\"FR-001-AC-2\")]\"##; }\n#[trace(\"FR-001-AC-3\")]\n#[test]\nfn real() {}\n",
        ),
        (
            "test_a.py",
            "# @pytest.mark.trace(\"FR-001-AC-4\")\ndef test_commented():\n    \"\"\"@pytest.mark.trace(\"FR-001-AC-5\")\"\"\"\n@pytest.mark.trace(\"FR-001-AC-6\")\ndef test_real():\n    pass\n",
        ),
        (
            "a.test.ts",
            "// trace(\"FR-001-AC-7\")\nit(\"commented\", () => { debug.trace(\"FR-001-AC-8\"); });\nit(\"real\", () => { trace(\"FR-001-AC-9\"); });\n",
        ),
    ] {
        std::fs::write(tests.join(name), source).unwrap();
    }
    let registry = registry(quoted_forms());
    let graph = bind(
        &quire_rs::symbols::extract_tree(&tests),
        registry.traceability().unwrap(),
    );
    let report =
        quire_rs::coverage::compute(&Spec::from_path(&spec), &registry, &graph, &spec).unwrap();
    let backed: BTreeSet<&str> = report
        .minted_targets
        .iter()
        .filter(|target| target.backed)
        .map(|target| target.id.as_str())
        .collect();
    assert_eq!(report.minted_targets.len(), 9);
    assert_eq!(
        backed,
        BTreeSet::from(["FR-001-AC-3", "FR-001-AC-6", "FR-001-AC-9"])
    );
    let advised: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|found| found.reason == REASON)
        .map(|found| found.message.as_str())
        .collect();
    assert_eq!(advised.len(), 4, "{advised:?}");
}

#[trace("FR-051-AC-78", "FR-051-AC-79")]
#[test]
fn a_python_comment_above_the_first_statement_of_a_block_is_read() {
    let one: &[(&str, &str)] = &[("TestA.test_first", "FR-001-AC-1")];
    let cases: &[Case] = &[
        (
            "first method of a class",
            "class TestA:\n    # trace: FR-001-AC-1\n    def test_first(self):\n        pass\n",
            one,
        ),
        (
            "first method, decorated",
            "class TestA:\n    # trace: FR-001-AC-1\n    @slow\n    def test_first(self):\n        pass\n",
            one,
        ),
        (
            "trailing a decorator",
            "class TestA:\n    @slow  # trace: FR-001-AC-1\n    def test_first(self):\n        pass\n",
            one,
        ),
        (
            "first statement of an if block",
            "if True:\n    # trace: FR-001-AC-1\n    def test_b():\n        pass\n",
            &[("test_b", "FR-001-AC-1")],
        ),
        (
            "trailing the class header",
            "class TestA:  # trace: FR-001-AC-1\n    def test_first(self):\n        pass\n",
            &[],
        ),
    ];
    assert_claims(comment_forms, "tests/test_a.py", cases);
    // A bound id yields no advisory, and a marker that is only quoted in that
    // comment yields one (AC-79).
    for (label, source, expected) in cases {
        if !expected.is_empty() {
            let found = graph(comment_forms(), "tests/test_a.py", source).outside_marker;
            assert!(found.is_empty(), "{label}: {found:?}");
        }
    }
    let quoted = "class TestA:\n    # @pytest.mark.trace(\"FR-001-AC-1\")\n    def test_first(self):\n        pass\n";
    let found = graph(quoted_forms(), "tests/test_a.py", quoted);
    assert!(claims(&found).is_empty(), "{:?}", found.verifies);
    let advised: Vec<(usize, &str)> = found
        .outside_marker
        .iter()
        .map(|found| (found.line, found.trace_id.as_str()))
        .collect();
    assert_eq!(advised, [(2, "FR-001-AC-1")]);
}

#[trace("FR-051-AC-22", "FR-051-AC-49")]
#[test]
fn the_advisory_names_a_line_that_binds() {
    let advised = |markers: Vec<Value>, source: &str| -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let tests = dir.path().join("tests");
        std::fs::create_dir_all(&tests).unwrap();
        std::fs::write(tests.join("a.rs"), source).unwrap();
        let registry = registry(markers);
        let graph = bind(
            &quire_rs::symbols::extract_tree(&tests),
            registry.traceability().unwrap(),
        );
        let report = quire_rs::coverage::compute(
            &Spec::from_path(dir.path()),
            &registry,
            &graph,
            dir.path(),
        )
        .unwrap();
        report
            .diagnostics
            .into_iter()
            .filter(|found| found.reason == REASON)
            .map(|found| found.message)
            .collect()
    };
    // A marker on a function that a fuzz target calls binds to the target.
    let helper = advised(
        quoted_forms(),
        "// #[trace(\"FR-001-AC-1\")]\nfn helper(d: &[u8]) {}\nfuzz_target!(|data: &[u8]| helper(data));\n",
    );
    assert_eq!(helper.len(), 1, "{helper:?}");
    assert!(
        helper[0].contains("write `MARK(\"FR-001-AC-1\")` on the test"),
        "{helper:?}"
    );
    // A comment template is written with a bare id.
    let comment = advised(templated_forms(), "// FR-001-AC-1\n#[test]\nfn t() {}\n");
    assert_eq!(comment.len(), 1, "{comment:?}");
    assert!(
        comment[0].ends_with("; write `/// Trace: FR-001-AC-1` on the test instead"),
        "{comment:?}"
    );
}

/// A form that spells the path reads a qualified attribute once, not once as
/// written and once more in its short spelling.
#[test]
#[trace("FR-051-AC-82")]
fn a_qualified_attribute_that_its_form_spells_is_read_once() {
    let markers = vec![form(
        "rust-qualified",
        "rust",
        r#"#\[(?:ix_trace_rs::)?trace\(((?:\s*"[^"]*"\s*,?)+)\)\]"#,
    )];
    let registry = registry(markers);
    let extraction = extract_file(
        "src/lib.rs",
        quire_rs::traceability::SourceLanguage::Rust,
        "#[ix_trace_rs::trace(\"FR-001-AC-1\")]\n#[test]\nfn holds() {}\n",
    );
    let graph = bind(&extraction, registry.traceability().unwrap());
    assert_eq!(graph.verifies.len(), 1);
    assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
}

/// A form whose template writes an Ada comment binds under the comment opener,
/// though its pattern starts at the word.
#[cfg(feature = "ada-symbols")]
#[test]
#[trace("FR-051-AC-85")]
fn an_ada_form_whose_template_writes_a_comment_binds_below_the_opener() {
    let markers = vec![json!({
        "name": "ada-line", "language": "ada",
        "pattern": r"Verifies:\s*(FR-[0-9]+-AC-[0-9]+)",
        "template": "--  Verifies: {ids}",
    })];
    let registry = registry(markers);
    let extraction = extract_file(
        "tests/lamp.adb",
        quire_rs::traceability::SourceLanguage::Ada,
        "package body Lamp_Tests is\n\n   --  Verifies: FR-001-AC-1\n   procedure Test_Switch_On (T : in out Test) is\n   begin\n      null;\n   end Test_Switch_On;\n\nend Lamp_Tests;\n",
    );
    let graph = bind(&extraction, registry.traceability().unwrap());
    let bound: Vec<_> = graph.verifies.iter().map(|r| r.trace_id.as_str()).collect();
    assert_eq!(bound, ["FR-001-AC-1"]);
}

#[trace("FR-051-AC-76", "FR-051-AC-77")]
#[test]
fn a_typescript_list_or_template_literal_marker_binds_each_id() {
    let cases: &[Case] = &[
        (
            "a lone template literal",
            "it(\"t\", () => { trace(`FR-001-AC-1`); });\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "a template literal in a list",
            "it(\"t\", () => { trace([`FR-001-AC-1`, \"FR-001-AC-2\"]); });\n",
            &[("t", "FR-001-AC-1"), ("t", "FR-001-AC-2")],
        ),
        (
            "a dotted name in a list",
            "it(\"t\", () => { trace([Req.login, \"FR-001-AC-1\", /* c */ 2]); });\n",
            &[("t", "FR-001-AC-1")],
        ),
        (
            "around the registration",
            "trace(`FR-001-AC-1`)(it(\"t\", () => {}));\n",
            &[("t", "FR-001-AC-1")],
        ),
    ];
    assert_claims(open_forms, "tests/a.test.ts", cases);
    let refused: &[Case] = &[
        (
            "an object in a list",
            "it(\"t\", () => { trace([{ id: 1 }, \"FR-001-AC-1\"]); });\n",
            &[],
        ),
        (
            "a list in a list",
            "it(\"t\", () => { trace([[\"FR-001-AC-1\"]]); });\n",
            &[],
        ),
        (
            "a substitution in a list",
            "it(\"t\", () => { trace([`FR-${n}`, \"FR-001-AC-1\"]); });\n",
            &[],
        ),
        (
            "a cast",
            "it(\"t\", () => { trace(\"FR-001-AC-1\" as Id); });\n",
            &[],
        ),
        (
            "a boolean",
            "it(\"t\", () => { trace(\"FR-001-AC-1\", true); });\n",
            &[],
        ),
        (
            "a computed value",
            "it(\"t\", () => { trace(\"FR-001\" + \"-AC-1\"); });\n",
            &[],
        ),
    ];
    assert_claims(open_forms, "tests/a.test.ts", refused);
}
