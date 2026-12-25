//! Reading a file takes work in proportion to its size (FR-051-AC-112).
//!
//! Generated tests put thousands of declarations side by side in one file. The
//! loops that look around a declaration count their steps, and twice as many
//! declarations may take about twice as many steps, whatever the machine does. A
//! loop that does not count is seen only by the clock, in `benches/symbols.rs`.

use ix_trace_rs::trace;
use serde_json::json;

use super::trace::{bind, SymbolGraph};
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
            comment("shell", "trace"),
            comment("c", "trace"),
            comment("cpp", "trace"),
            {"name": "csharp", "language": "csharp", "syntax": "csharp_attribute",
                "pattern": r#"Trace\(("[^"]*")\)"#},
            {"name": "java", "language": "java", "syntax": "java_annotation",
                "pattern": r#"@Trace\(("[^"]*")\)"#},
            {"name": "go", "language": "go", "syntax": "go_call",
                "pattern": r#"ixtrace\.Verifies\(\w+, ("[^"]*")\)"#}
                    ],
        "implements": [
            {"name": "rust-doc", "language": "rust", "pattern": r"(?m)^\s*///\s*Implements:\s*([^\n]+)"},
            comment("shell", "implements"),
            {"name": "ada", "language": "ada", "pattern": r"--\s*implements:\s*(FR-[0-9]+-AC-[0-9]+)"}
        ],
        "formalizes": [
            {"name": "qsl", "language": "qsl", "pattern": r"//\s*formalizes:\s*(.+)$"}
        ]
    }}))
    .expect("trace model")
}

/// `head`, then `declaration` for each number in place of `%%`, then `tail` with
/// `line` for each number in place of its own `%%`.
fn file(count: usize, head: &str, declaration: &str, tail: [&str; 3]) -> String {
    let repeated = |text: &str| {
        (0..count)
            .map(|number| text.replace("%%", &number.to_string()))
            .collect::<String>()
    };
    let [before, line, after] = tail;
    format!(
        "{head}{}{before}{}{after}",
        repeated(declaration),
        repeated(line)
    )
}

/// The file at `path` takes about twice the steps for twice the declarations.
/// `found` counts in the graph what each declaration adds, which shows that every
/// one of them went through the loops.
fn assert_linear(
    path: &str,
    head: &str,
    declaration: &str,
    tail: [&str; 3],
    found: impl Fn(&SymbolGraph) -> usize,
) {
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
            assert_eq!(found(&bind(&extraction, &model)), count, "{path}");
        })
    };
    let (single, double) = (steps_for(DECLARATIONS), steps_for(2 * DECLARATIONS));
    assert!(single >= DECLARATIONS, "{path}: {single} steps");
    assert!(
        double * 10 <= single * 22,
        "{path}: {single} steps for {DECLARATIONS} declarations, {double} for twice as many"
    );
}

fn bound(graph: &SymbolGraph) -> usize {
    graph.verifies.len() + graph.implements.len()
}

const NO_TAIL: [&str; 3] = [""; 3];

#[cfg(feature = "rust-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_rust_siblings_take_linear_work() {
    assert_linear(
        "src/lamp.rs",
        "",
        "/// See FR-009.\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn lamp_%%() {}\n\n",
        NO_TAIL,
        bound,
    );
}

#[cfg(feature = "python-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_python_siblings_take_linear_work() {
    assert_linear(
        "tests/test_lamp.py",
        "import pytest\n\n",
        "# See FR-009.\n@pytest.mark.trace(\"FR-001-AC-1\")\ndef test_lamp_%%():\n    pass\n\n",
        NO_TAIL,
        bound,
    );
}

#[cfg(feature = "typescript-symbols")]
#[trace("FR-051-AC-94", "FR-051-AC-112")]
#[test]
fn many_typescript_and_javascript_siblings_take_linear_work() {
    for path in ["tests/lamp.test.ts", "tests/lamp.test.js"] {
        assert_linear(
            path,
            "",
            "// See FR-009.\nit('lamp %%', () => {\n  trace(\"FR-001-AC-1\");\n});\n\n",
            NO_TAIL,
            bound,
        );
    }
}

#[cfg(feature = "shell-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_shell_siblings_take_linear_work() {
    assert_linear(
        "scripts/lamp.sh",
        "#!/bin/sh\n",
        "# implements: FR-001-AC-1\nlamp_%%() { :; }\nready=%% # See FR-009.\n\n",
        NO_TAIL,
        bound,
    );
}

#[cfg(feature = "c-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_c_siblings_take_linear_work() {
    assert_linear(
        "tests/lamp.c",
        "#include \"unity.h\"\n\n",
        "// trace: FR-001-AC-1\nvoid lamp_%%(void) { }\n\n",
        [
            "int main(void) {\n  UNITY_BEGIN();\n",
            "  RUN_TEST(lamp_%%);\n",
            "  return UNITY_END();\n}\n",
        ],
        bound,
    );
}

#[cfg(feature = "cpp-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_cpp_siblings_take_linear_work() {
    assert_linear(
        "tests/lamp.cpp",
        "#include <gtest/gtest.h>\n\n",
        "// trace: FR-001-AC-1\nTEST(Lamp, On%%) { }\n\n",
        NO_TAIL,
        bound,
    );
}

/// A test that compares a call with a value of its own looks for the function that
/// it calls. Each test here repeats the calculation of its subject, so that each
/// gives a suspicion.
#[cfg(any(
    feature = "rust-symbols",
    feature = "python-symbols",
    feature = "typescript-symbols"
))]
fn assert_linear_with_oracles(path: &str, head: &str, declaration: &str) {
    assert_linear(path, head, declaration, NO_TAIL, |graph| {
        assert_eq!(graph.verifies.len(), graph.suspicions.len(), "{path}");
        graph.suspicions.len()
    });
}

#[cfg(feature = "rust-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_rust_tests_with_an_expected_value_take_linear_work() {
    assert_linear_with_oracles(
        "src/lamp.rs",
        "",
        "fn lamp_%%(value: u32) -> u32 {\n    value * 2\n}\n\n\
         #[trace(\"FR-001-AC-1\")]\n#[test]\nfn lights_%%() {\n    let value = 2;\n    \
         let expected = value * 2;\n    assert_eq!(lamp_%%(value), expected);\n}\n\n",
    );
}

#[cfg(feature = "python-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_python_tests_with_an_expected_value_take_linear_work() {
    assert_linear_with_oracles(
        "tests/test_lamp.py",
        "import pytest\n\n",
        "def lamp_%%(value):\n    return value * 2\n\n\n\
         @pytest.mark.trace(\"FR-001-AC-1\")\ndef test_lamp_%%():\n    value = 2\n    \
         expected = value * 2\n    assert lamp_%%(value) == expected\n\n\n",
    );
}

#[cfg(feature = "typescript-symbols")]
#[trace("FR-051-AC-94", "FR-051-AC-112")]
#[test]
fn many_script_tests_with_an_expected_value_take_linear_work() {
    for path in ["tests/lamp.test.ts", "tests/lamp.test.js"] {
        assert_linear_with_oracles(
            path,
            "",
            "function lamp%%(value) {\n  return value * 2;\n}\n\n\
             it('lights %%', () => {\n  trace(\"FR-001-AC-1\");\n  const value = 2;\n  \
             const expected = value * 2;\n  expect(lamp%%(value)).toBe(expected);\n});\n\n",
        );
    }
}

/// A module holds the text of all its functions, so it reads every line that one
/// of them carries, and reports the line it stands on.
#[cfg(feature = "rust-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_textual_implements_lines_in_one_module_take_linear_work() {
    const END: [&str; 3] = ["}\n", "", ""];
    assert_linear(
        "src/lamp.rs",
        "mod lamp {\n",
        "    /// Implements: FR-001-AC-1\n    pub fn on_%%() {}\n\n",
        END,
        |graph| {
            // Once for each function, and once for the module.
            assert_eq!(graph.implements.len(), graph.legacy_implements.len() + 1);
            graph.legacy_implements.len()
        },
    );
    assert_linear(
        "src/lamp.rs",
        "mod lamp {\n",
        "    /// Implements: FR-001-AC-1..FR-001-AC-3\n    pub fn on_%%() {}\n\n",
        END,
        |graph| graph.range_diagnostics.len(),
    );
}

#[cfg(feature = "shell-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_shell_ranges_take_linear_work() {
    assert_linear(
        "scripts/lamp.sh",
        "#!/bin/sh\n\nset -eu\n\n",
        "# trace: FR-001-AC-1..FR-001-AC-3\nlamp_%%() { :; }\n\n",
        NO_TAIL,
        |graph| {
            let owners = graph
                .range_diagnostics
                .iter()
                .map(|range| range.symbol.as_str())
                .collect::<std::collections::BTreeSet<_>>();
            assert!(!owners.contains("entry_point"));
            owners.len()
        },
    );
}

#[cfg(feature = "ada-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_ada_siblings_take_linear_work() {
    assert_linear(
        "src/lamp.adb",
        "package body Lamp is\n\n",
        "   --  implements: FR-001-AC-1\n   procedure On_%% is\n   begin\n      null;\n   end On_%%;\n\n",
        ["end Lamp;\n", "", ""],
        bound,
    );
}

#[cfg(feature = "ada-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_ada_registrations_take_linear_work() {
    assert_linear(
        "src/lamp.adb",
        "package body Lamp is\n\n",
        "   --  implements: FR-001-AC-1\n   procedure On_%% is\n   begin\n      null;\n   end On_%%;\n\n",
        [
            "   procedure Register_Tests (T : in out Test_Case) is\n   begin\n",
            "      Register_Routine (T, On_%%'Access, \"on\");\n",
            "   end Register_Tests;\nend Lamp;\n",
        ],
        // A registered procedure is a test, which `implements` does not mark.
        |graph| {
            assert!(graph.implements.is_empty());
            graph
                .defined_in
                .iter()
                .filter(|(_, name, _)| name.contains("On_"))
                .count()
        },
    );
}

#[cfg(feature = "csharp-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_csharp_siblings_take_linear_work() {
    assert_linear(
        "tests/LampTests.cs",
        "using Xunit;\n\npublic class LampTests\n{\n",
        "    // See FR-009.\n    [Trace(\"FR-001-AC-1\")]\n    [Fact]\n    public void On%%() { }\n\n",
        ["}\n", "", ""],
        bound,
    );
}

#[cfg(feature = "java-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_java_siblings_take_linear_work() {
    assert_linear(
        "src/LampTest.java",
        "import org.junit.jupiter.api.Test;\n\nclass LampTest {\n",
        "    // See FR-009.\n    @Trace(\"FR-001-AC-1\")\n    @Test\n    void on%%() { }\n\n",
        ["}\n", "", ""],
        bound,
    );
}

#[cfg(feature = "go-symbols")]
#[trace("FR-051-AC-112")]
#[test]
fn many_go_siblings_take_linear_work() {
    assert_linear(
        "lamp_test.go",
        "package lamp\n\nimport (\n\t\"testing\"\n\n\t\"github.com/agent-ix/ix-trace-go/ixtrace\"\n)\n\n",
        "// See FR-009.\nfunc TestLamp%%(t *testing.T) {\n\tixtrace.Verifies(t, \"FR-001-AC-1\")\n}\n\n",
        NO_TAIL,
        bound,
    );
}

#[trace("FR-051-AC-112")]
#[test]
fn many_qsl_siblings_take_linear_work() {
    assert_linear(
        "spec/lamp.qsl",
        "",
        "// formalizes: FR-001-AC-1\n// See FR-009.\nevent lamp_%% {\n}\n\n",
        NO_TAIL,
        |graph| graph.formalizes.len(),
    );
}
