//! Reading a file takes work in proportion to its size (FR-051-AC-89).
//!
//! Generated tests put thousands of declarations side by side in one file. The
//! loops that look around a declaration count their steps, and twice as many
//! declarations may take about twice as many steps, whatever the machine does.

use ix_trace_rs::trace;
use serde_json::json;

use super::trace::bind;
use super::{extract_file, language_of, steps};
use crate::traceability::TraceabilityModel;

const DECLARATIONS: usize = 200;

fn model() -> TraceabilityModel {
    let comment = |language: &str, word: &str| {
        json!({
            "name": format!("{language}-{word}"), "language": language, "syntax": "comment",
            "pattern": format!(r"(?://|#)\s*{word}:\s*(.+)$")
        })
    };
    serde_json::from_value(json!({"trace_tags": {
        "markers": [
            {"name": "rust", "language": "rust", "pattern": r"#\[trace\(([^)]*)\)\]"},
            {"name": "python", "language": "python", "pattern": r"@pytest\.mark\.trace\(([^)]*)\)"},
            {"name": "ts", "language": "typescript", "pattern": r"\btrace\(([^)]*)\)"},
            comment("c", "trace"),
            comment("cpp", "trace")
        ],
        "implements": [comment("shell", "implements")]
    }}))
    .expect("trace model")
}

/// `head`, then `declaration` for each number in place of `@`, then `tail` with
/// `line` for each number in place of its own `@`.
fn file(count: usize, head: &str, declaration: &str, tail: [&str; 3]) -> String {
    let repeated = |text: &str| {
        (0..count)
            .map(|number| text.replace('@', &number.to_string()))
            .collect::<String>()
    };
    let [before, line, after] = tail;
    format!(
        "{head}{}{before}{}{after}",
        repeated(declaration),
        repeated(line)
    )
}

fn assert_linear(path: &str, head: &str, declaration: &str, tail: [&str; 3]) {
    let model = model();
    let language = language_of(std::path::Path::new(path)).expect("a supported extension");
    let steps_for = |count: usize| {
        let source = file(count, head, declaration, tail);
        steps::taken(|| {
            let extraction = extract_file(path, language, &source);
            assert!(
                extraction.diagnostics.is_empty(),
                "{path}: {:#?}",
                extraction.diagnostics
            );
            let graph = bind(&extraction, &model);
            // Every declaration went through the loops that count.
            assert_eq!(
                graph.verifies.len() + graph.implements.len(),
                count,
                "{path}"
            );
        })
    };
    let (single, double) = (steps_for(DECLARATIONS), steps_for(2 * DECLARATIONS));
    assert!(single >= DECLARATIONS, "{path}: {single} steps");
    assert!(
        double * 10 <= single * 22,
        "{path}: {single} steps for {DECLARATIONS} declarations, {double} for twice as many"
    );
}

const NO_TAIL: [&str; 3] = [""; 3];

#[cfg(feature = "rust-symbols")]
#[trace("FR-051-AC-89")]
#[test]
fn many_rust_siblings_take_linear_work() {
    assert_linear(
        "src/lamp.rs",
        "",
        "/// See FR-009.\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn lamp_@() {}\n\n",
        NO_TAIL,
    );
}

#[cfg(feature = "python-symbols")]
#[trace("FR-051-AC-89")]
#[test]
fn many_python_siblings_take_linear_work() {
    assert_linear(
        "tests/test_lamp.py",
        "import pytest\n\n",
        "# See FR-009.\n@pytest.mark.trace(\"FR-001-AC-1\")\ndef test_lamp_@():\n    pass\n\n",
        NO_TAIL,
    );
}

#[cfg(feature = "typescript-symbols")]
#[trace("FR-051-AC-86", "FR-051-AC-89")]
#[test]
fn many_typescript_and_javascript_siblings_take_linear_work() {
    for path in ["tests/lamp.test.ts", "tests/lamp.test.js"] {
        assert_linear(
            path,
            "",
            "// See FR-009.\nit('lamp @', () => {\n  trace(\"FR-001-AC-1\");\n});\n\n",
            NO_TAIL,
        );
    }
}

#[cfg(feature = "shell-symbols")]
#[trace("FR-051-AC-89")]
#[test]
fn many_shell_siblings_take_linear_work() {
    assert_linear(
        "scripts/lamp.sh",
        "#!/bin/sh\n",
        "# implements: FR-001-AC-1\nlamp_@() { :; }\nready=@ # See FR-009.\n\n",
        NO_TAIL,
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-89")]
#[test]
fn many_c_siblings_take_linear_work() {
    assert_linear(
        "tests/lamp.c",
        "#include \"unity.h\"\n\n",
        "// trace: FR-001-AC-1\nvoid lamp_@(void) { }\n\n",
        [
            "int main(void) {\n  UNITY_BEGIN();\n",
            "  RUN_TEST(lamp_@);\n",
            "  return UNITY_END();\n}\n",
        ],
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-89")]
#[test]
fn many_cpp_siblings_take_linear_work() {
    assert_linear(
        "tests/lamp.cpp",
        "#include <gtest/gtest.h>\n\n",
        "// trace: FR-001-AC-1\nTEST(Lamp, On@) { }\n\n",
        NO_TAIL,
    );
}
