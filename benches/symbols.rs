//! Time to extract one file and bind its tags, at N, 2N and 4N declarations.
//!
//! `src/symbols/many_siblings.rs` counts the steps of the loops that count, on the
//! same shapes. The clock sees the other loops too. Linear work keeps the elements
//! per second of one shape about equal over the three sizes.
//!
//! Run with `cargo bench --bench symbols`, and with `--features
//! c-symbols,cpp-symbols,ada-symbols,csharp-symbols,java-symbols,go-symbols` for
//! the languages that are not in the default build.

use std::path::Path;

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use quire_rs::symbols::trace::bind;
use quire_rs::symbols::{extract_file, language_of};
use quire_rs::traceability::TraceabilityModel;
use serde_json::json;

const DECLARATIONS: usize = 500;

/// One generated file: `head`, `declaration` once for each number in place of `%%`,
/// then `close`, with `line` once for each number between its two parts.
struct Shape {
    name: &'static str,
    path: &'static str,
    head: &'static str,
    declaration: &'static str,
    line: &'static str,
    close: [&'static str; 2],
}

const SHAPES: [Shape; 13] = [
    Shape {
        name: "rust",
        path: "src/lamp.rs",
        head: "",
        declaration: "fn lamp_%%(value: u32) -> u32 {\n    value * 2\n}\n\n/// See FR-009.\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn lights_%%() {\n    let value = 2;\n    let expected = value * 2;\n    assert_eq!(lamp_%%(value), expected);\n}\n\n",
        line: "",
        close: ["", ""],
    },
    Shape {
        name: "rust_module",
        path: "src/lamp.rs",
        head: "mod lamp {\n",
        declaration: "    /// Implements: FR-001-AC-1\n    pub fn on_%%() {}\n\n",
        line: "",
        close: ["}\n", ""],
    },
    Shape {
        name: "python",
        path: "tests/test_lamp.py",
        head: "import pytest\n\n",
        declaration: "def lamp_%%(value):\n    return value * 2\n\n\n# See FR-009.\n@pytest.mark.trace(\"FR-001-AC-1\")\ndef test_lamp_%%():\n    value = 2\n    expected = value * 2\n    assert lamp_%%(value) == expected\n\n\n",
        line: "",
        close: ["", ""],
    },
    Shape {
        name: "typescript",
        path: "tests/lamp.test.ts",
        head: "",
        declaration: SCRIPT,
        line: "",
        close: ["", ""],
    },
    Shape {
        name: "javascript",
        path: "tests/lamp.test.js",
        head: "",
        declaration: SCRIPT,
        line: "",
        close: ["", ""],
    },
    Shape {
        name: "shell",
        path: "scripts/lamp.sh",
        head: "#!/bin/sh\n\nset -eu\n\n",
        declaration: "# implements: FR-001-AC-1\n# trace: FR-001-AC-1..FR-001-AC-3\nlamp_%%() { :; }\nready=%% # See FR-009.\n\n",
        line: "",
        close: ["", ""],
    },
    Shape {
        name: "c",
        path: "tests/lamp.c",
        head: "#include \"unity.h\"\n\n",
        declaration: "// trace: FR-001-AC-1\nvoid lamp_%%(void) { }\n\n",
        line: "  RUN_TEST(lamp_%%);\n",
        close: [
            "int main(void) {\n  UNITY_BEGIN();\n",
            "  return UNITY_END();\n}\n",
        ],
    },
    Shape {
        name: "cpp",
        path: "tests/lamp.cpp",
        head: "#include <gtest/gtest.h>\n\n",
        declaration: "// trace: FR-001-AC-1\nTEST(Lamp, On%%) { }\n\n",
        line: "",
        close: ["", ""],
    },
    Shape {
        name: "ada",
        path: "src/lamp.adb",
        head: "package body Lamp is\n\n",
        declaration: "   --  implements: FR-001-AC-1\n   procedure On_%% is\n   begin\n      null;\n   end On_%%;\n\n",
        line: "",
        close: ["end Lamp;\n", ""],
    },
    Shape {
        name: "csharp",
        path: "tests/LampTests.cs",
        head: "using Xunit;\n\npublic class LampTests\n{\n",
        declaration: "    // See FR-009.\n    [Trace(\"FR-001-AC-1\")]\n    [Fact]\n    public void On%%() { }\n\n",
        line: "",
        close: ["}\n", ""],
    },
    Shape {
        name: "java",
        path: "src/LampTest.java",
        head: "import org.junit.jupiter.api.Test;\n\nclass LampTest {\n",
        declaration: "    // See FR-009.\n    @Trace(\"FR-001-AC-1\")\n    @Test\n    void on%%() { }\n\n",
        line: "",
        close: ["}\n", ""],
    },
    Shape {
        name: "go",
        path: "lamp_test.go",
        head: "package lamp\n\nimport (\n\t\"testing\"\n\n\t\"github.com/agent-ix/ix-trace-go/ixtrace\"\n)\n\n",
        declaration: "// See FR-009.\nfunc TestLamp%%(t *testing.T) {\n\tixtrace.Verifies(t, \"FR-001-AC-1\")\n}\n\n",
        line: "",
        close: ["", ""],
    },
    Shape {
        name: "qsl",
        path: "spec/lamp.qsl",
        head: "",
        declaration: "// formalizes: FR-001-AC-1\n// See FR-009.\nevent lamp_%% {\n}\n\n",
        line: "",
        close: ["", ""],
    },
];

const SCRIPT: &str = "function lamp%%(value) {\n  return value * 2;\n}\n\n// See FR-009.\nit('lights %%', () => {\n  trace(\"FR-001-AC-1\");\n  const value = 2;\n  const expected = value * 2;\n  expect(lamp%%(value)).toBe(expected);\n});\n\n";

impl Shape {
    fn source(&self, count: usize) -> String {
        let repeated = |text: &str| {
            (0..count)
                .map(|number| text.replace("%%", &number.to_string()))
                .collect::<String>()
        };
        let [open, end] = self.close;
        format!(
            "{}{}{open}{}{end}",
            self.head,
            repeated(self.declaration),
            repeated(self.line)
        )
    }
}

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

fn bench_symbols(c: &mut Criterion) {
    let model = model();
    let mut group = c.benchmark_group("symbols");
    group.sample_size(10);
    for shape in &SHAPES {
        let language = language_of(Path::new(shape.path)).expect("a supported extension");
        let small = extract_file(shape.path, language, &shape.source(1));
        if !small.unavailable_languages.is_empty() {
            eprintln!(
                "symbols/{}: this build has no adapter, left out",
                shape.name
            );
            continue;
        }
        assert!(
            small.diagnostics.is_empty(),
            "{}: {:#?}",
            shape.name,
            small.diagnostics
        );
        for count in [DECLARATIONS, 2 * DECLARATIONS, 4 * DECLARATIONS] {
            let source = shape.source(count);
            group.throughput(Throughput::Elements(count as u64));
            group.bench_with_input(BenchmarkId::new(shape.name, count), &source, |b, source| {
                b.iter(|| {
                    let extraction = extract_file(shape.path, language, black_box(source));
                    black_box(bind(&extraction, &model))
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bench_symbols);
criterion_main!(benches);
