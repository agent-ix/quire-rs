//! The marks of Go: a call in a test, a directive above code (FR-051-AC-107 to AC-109).

use ix_trace_rs::trace;
use quire_rs::traceability::TraceabilityModel;
use serde_json::{json, Value};

const ID: &str =
    "[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*";

/// The form of a mark on a test, as a module declares it.
fn call_form() -> Value {
    json!({"name": "go-trace-call", "language": "go", "syntax": "go_call",
        "pattern": format!(
            r#"\Aixtrace\.Verifies\([\p{{L}}_][\p{{L}}\p{{N}}_]*, ("{ID}"(?:, "{ID}")*)\)\z"#),
        "template": "ixtrace.Verifies(t, {ids})"})
}

/// The form of a mark on production code.
fn directive_form() -> Value {
    json!({"name": "go-implements-directive", "language": "go", "syntax": "comment",
        "pattern": format!(r"\A//ix:implements[ \t]+({ID}(?:,[ \t]*{ID})*)\z"),
        "template": "//ix:implements {ids}"})
}

fn load(section: &str, form: Value) -> Result<TraceabilityModel, String> {
    let model: TraceabilityModel = serde_json::from_value(json!({"trace_tags": {section: [form]}}))
        .map_err(|error| error.to_string())?;
    let faults = model.validate();
    if faults.is_empty() {
        Ok(model)
    } else {
        Err(format!("{faults:?}"))
    }
}

fn with(mut form: Value, key: &str, value: Option<Value>) -> Value {
    match value {
        Some(value) => form[key] = value,
        None => drop(form.as_object_mut().unwrap().remove(key)),
    }
    form
}

#[trace("FR-051-AC-107", "FR-051-AC-109")]
#[test]
fn a_go_form_loads_only_with_its_own_syntax() {
    load("markers", call_form()).expect("a call form loads");
    load("implements", directive_form()).expect("a directive form loads");
    for syntax in [Some("comment"), Some("java_annotation"), None] {
        let form = with(call_form(), "syntax", syntax.map(Value::from));
        let error = load("markers", form).expect_err("no call form");
        assert!(error.contains("go-trace-call"), "{syntax:?}: {error}");
    }
    for syntax in [Some("go_call"), Some("rust_attribute"), None] {
        let form = with(directive_form(), "syntax", syntax.map(Value::from));
        let error = load("implements", form).expect_err("no directive form");
        assert!(
            error.contains("go-implements-directive"),
            "{syntax:?}: {error}"
        );
    }
    for language in [
        "rust",
        "python",
        "typescript",
        "c",
        "cpp",
        "shell",
        "ada",
        "csharp",
        "java",
    ] {
        for section in ["markers", "implements"] {
            let form = with(call_form(), "language", Some(json!(language)));
            let error = load(section, form).expect_err(language);
            assert!(error.contains("go-trace-call"), "{error}");
        }
    }
    for template in [
        None,
        Some("ixtrace.Verifies"),
        Some("(t, {ids})"),
        Some("//ix:verifies {ids}"),
        Some("a b(t, {ids})"),
        Some("ixtrace.(t, {ids})"),
    ] {
        let form = with(call_form(), "template", template.map(Value::from));
        let error = load("markers", form).expect_err("no callee");
        assert!(error.contains("go-trace-call"), "{template:?}: {error}");
        assert!(error.contains("template"), "{template:?}: {error}");
    }
}

#[cfg(feature = "go-symbols")]
mod with_adapter {
    use std::path::Path;

    use quire_rs::coverage::compute;
    use quire_rs::symbols::call_marks::CallProblem;
    use quire_rs::symbols::trace::{bind, SymbolGraph};
    use quire_rs::symbols::{extract_file, extract_tree_scoped};
    use quire_rs::traceability::SourceLanguage;
    use quire_rs::{Registry, Spec};

    use super::*;

    fn model() -> TraceabilityModel {
        let model = json!({"trace_tags": {
            "markers": [call_form()], "implements": [directive_form()]}});
        serde_json::from_value(model).unwrap()
    }

    fn graph(source: &str) -> SymbolGraph {
        let extraction = extract_file("plant/pump_test.go", SourceLanguage::Go, source);
        assert_eq!(extraction.unread_sources(), [], "{source}");
        bind(&extraction, &model())
    }

    /// Each claim as `<relation> <symbol> <id>`.
    fn claims(graph: &SymbolGraph) -> Vec<String> {
        let tests = graph.verifies.iter();
        let code = graph.implements.iter();
        let mut claims: Vec<String> = tests
            .map(|claim| format!("T {} {}", claim.symbol, claim.trace_id))
            .chain(code.map(|claim| format!("I {} {}", claim.symbol, claim.trace_id)))
            .collect();
        claims.sort();
        claims
    }

    /// Each finding as `<line> <function> <problem> <cause>`.
    fn findings(graph: &SymbolGraph) -> Vec<String> {
        let findings = graph.call_findings.iter();
        findings
            .map(|found| {
                let problem = match found.problem {
                    CallProblem::NotLiteral => "literal",
                    CallProblem::NotEvidence => "evidence",
                };
                let function = found.function.as_deref().unwrap_or("-");
                format!("{} {function} {problem} {}", found.line, found.cause)
            })
            .collect()
    }

    /// A test whose body starts on line 4.
    fn test(body: &str) -> String {
        format!("package plant\n\nfunc TestP(t *testing.T) {{\n{body}\n}}\n")
    }

    #[trace("FR-051-AC-107")]
    #[test]
    fn a_call_binds_the_test_function_around_it() {
        for body in [
            "ixtrace.Verifies(t, \"FR-1\")",
            "ixtrace.Verifies(t, `FR-1`)",
            "ixtrace.Verifies(\n\tt, // the test\n\t\"FR-1\", /* why */\n)",
            "ixtrace .\n Verifies (t,\"FR-1\",);",
            "if deep { for { switch { case true: ixtrace.Verifies(t, \"FR-1\") } } }",
            "t.Run(\"a\", func(t *testing.T) { t.Run(\"b\", func(u *testing.T) { ixtrace.Verifies(u, \"FR-1\") }) })",
            "defer func() { ixtrace.Verifies(t, \"FR-1\") }()",
            "go func() { ixtrace.Verifies(t, \"FR-1\") }()",
            "for _, tc := range []struct{ name string }{{\"a\"}} { ixtrace.Verifies(t, \"FR-1\") }",
        ] {
            let graph = graph(&test(body));
            assert_eq!(claims(&graph), ["T TestP FR-1"], "{body}");
            assert_eq!(findings(&graph), [""; 0], "{body}");
        }
        let kinds = "package plant\n\nfunc BenchmarkP(b *testing.B) { ixtrace.Verifies(b, \"FR-1\") }\n\nfunc FuzzP(f *testing.F) {\n\tixtrace.Verifies(f, \"FR-2\")\n\tf.Fuzz(func(t *testing.T, a []byte) { ixtrace.Verifies(t, \"FR-3\", \"FR-4\") })\n}\n";
        assert_eq!(
            claims(&graph(kinds)),
            [
                "T BenchmarkP FR-1",
                "T FuzzP FR-2",
                "T FuzzP FR-3",
                "T FuzzP FR-4"
            ]
        );
    }

    #[trace("FR-051-AC-107")]
    #[test]
    fn the_same_text_elsewhere_binds_nothing_and_is_not_reported() {
        for body in [
            "// ixtrace.Verifies(t, \"FR-1\")",
            "/* ixtrace.Verifies(t, \"FR-1\") */",
            "s := `ixtrace.Verifies(t, \"FR-1\")`; _ = s",
            "s := \"ixtrace.Verifies(t, \\\"FR-1\\\")\"; _ = s",
            // Another name than the form names, which only the runner can see.
            "tr.Verifies(t, \"FR-1\")",
            "Verifies(t, \"FR-1\")",
            "ixtrace.Verify(t, \"FR-1\")",
            "a.ixtrace.Verifies(t, \"FR-1\")",
            "suite().Verifies(t, \"FR-1\")",
            "t.Log(\"FR-1\", tc.id)",
        ] {
            let graph = graph(&test(body));
            assert_eq!(claims(&graph), [""; 0], "{body}");
            assert_eq!(findings(&graph), [""; 0], "{body}");
        }
    }

    #[trace("FR-051-AC-108")]
    #[test]
    fn a_call_with_an_unreadable_argument_binds_none_of_its_ids() {
        for (arguments, cause) in [
            ("t, ID", "ID"),
            ("t, \"FR-1\", ID", "ID"),
            ("t, ID, \"FR-1\"", "ID"),
            ("t, tc.id", "tc.id"),
            ("t, \"FR-\" + \"1\"", "\"FR-\" + \"1\""),
            ("t, \"FR-1\", ids...", "ids..."),
            ("t, \"FR\\u002d1\"", "\"FR\\u002d1\""),
            ("t, \"FR-1\", `a\"b`", "`a\"b`"),
            ("t, `FR-1\n`", "`FR-1..."),
            ("t, \"FR-1\", \"oops\"", "\"oops\""),
            ("t, \"\"", "\"\""),
            ("t, \" FR-1\"", "\" FR-1\""),
            ("t, \"FR-1..FR-3\"", "\"FR-1..FR-3\""),
            ("t, (\"FR-1\")", "(\"FR-1\")"),
            ("t, string(\"FR-1\")", "string(\"FR-1\")"),
            ("s.T(), \"FR-1\"", "s.T()"),
            ("s.t, \"FR-1\"", "s.t"),
            ("\"FR-1\"", "\"FR-1\""),
            ("nil, \"FR-1\"", "nil"),
            ("t", "ixtrace.Verifies(t)"),
            ("", "ixtrace.Verifies()"),
        ] {
            let graph = graph(&test(&format!("ixtrace.Verifies({arguments})")));
            assert_eq!(claims(&graph), [""; 0], "{arguments}");
            let expected = format!("4 TestP literal {cause}");
            assert_eq!(findings(&graph), [expected], "{arguments}");
        }
        for keyword in ["go", "defer"] {
            let statement = format!("{keyword} ixtrace.Verifies(t, \"FR-1\")");
            let graph = graph(&test(&statement));
            assert_eq!(claims(&graph), [""; 0], "{statement}");
            assert_eq!(findings(&graph), [format!("4 TestP literal {statement}")]);
        }
        // A readable call beside it still binds.
        let both = "ixtrace.Verifies(t, \"FR-1\")\nixtrace.Verifies(t, tc.id)";
        let graph = graph(&test(both));
        assert_eq!(claims(&graph), ["T TestP FR-1"]);
        assert_eq!(findings(&graph), ["5 TestP literal tc.id"]);
    }

    #[trace("FR-051-AC-108")]
    #[test]
    fn a_call_outside_a_test_binds_nothing_and_is_reported() {
        let source = "package plant\n\nfunc mark(t *testing.T, id string) {\n\tixtrace.Verifies(t, id)\n}\n\nfunc (s *Suite) TestP() {\n\tixtrace.Verifies(t, \"FR-1\")\n}\n\nvar run = func(t *testing.T) {\n\tixtrace.Verifies(t, \"FR-2\")\n\tixtrace.Verifies(t, id)\n}\n\nfunc _() { ixtrace.Verifies(t, \"FR-3\") }\n";
        let graph = graph(source);
        assert_eq!(claims(&graph), [""; 0]);
        assert_eq!(
            findings(&graph),
            [
                "4 mark evidence id",
                "8 Suite.TestP evidence ixtrace.Verifies(t, \"FR-1\")",
                "12 - evidence ixtrace.Verifies(t, \"FR-2\")",
                "13 - evidence id",
                "16 - evidence ixtrace.Verifies(t, \"FR-3\")",
            ]
        );
    }

    #[trace("FR-051-AC-109")]
    #[test]
    fn a_directive_binds_the_declaration_below_it() {
        for (code, expected) in [
            ("//ix:implements FR-1\nfunc F() {}", &["I F FR-1"][..]),
            ("//ix:implements FR-1\nfunc (p *P) F() {}", &["I P.F FR-1"]),
            ("//ix:implements FR-1\ntype T struct{}", &["I T FR-1"]),
            ("//ix:implements FR-1\ntype T = int", &["I T FR-1"]),
            (
                "// F starts.\n//\n//ix:implements FR-1, FR-2-AC-1  \n//go:noinline\nfunc F() {}",
                &["I F FR-1", "I F FR-2-AC-1"],
            ),
            (
                "//ix:implements FR-1\n/* why */\n/* a\n b */ func F() {}",
                &["I F FR-1"],
            ),
            (
                "var x int // x\n//ix:implements FR-1\nfunc F() {}",
                &["I F FR-1"],
            ),
            (
                "//ix:implements FR-1\nfunc init() {}\n\n//ix:implements FR-2\nfunc init() {}",
                &["I init FR-1", "I init FR-2"],
            ),
            (
                "type (\n\t//ix:implements FR-1\n\tA int\n\t//ix:implements FR-2\n\tB = int\n\tC int\n)",
                &["I A FR-1", "I B FR-2"],
            ),
            (
                "//ix:implements FR-1\ntype (\n\t//ix:implements FR-2\n\tA int\n)",
                &["I A FR-1", "I A FR-2"],
            ),
        ] {
            for line_end in ["\n", "\r\n"] {
                let source = format!("package plant\n\n{code}\n").replace('\n', line_end);
                let graph = graph(&source);
                assert_eq!(claims(&graph), expected, "{code}");
                assert_eq!(graph.partial_syntax_matches, [], "{code}");
            }
        }
    }

    #[trace("FR-051-AC-109")]
    #[test]
    fn a_directive_elsewhere_binds_nothing() {
        for code in [
            "// ix:implements FR-1\nfunc F() {}",
            "/*ix:implements FR-1*/\nfunc F() {}",
            "/*\n//ix:implements FR-1\n*/\nfunc F() {}",
            "/* a */ //ix:implements FR-1\nfunc F() {}",
            "//ix:implements FR-1\n\nfunc F() {}",
            "//ix:implements FR-1\n\n// F starts.\nfunc F() {}",
            "func F() {} //ix:implements FR-1",
            "func F() { //ix:implements FR-1\n}",
            "func F() {\n\t//ix:implements FR-1\n\ttype L int\n}",
            "var x int //ix:implements FR-1\nfunc F() {}",
            "//ix:implements FR-1\nvar x int\n\nfunc F() {}",
            "//ix:implements FR-1\nconst x = 1\n\nfunc F() {}",
            "//ix:implements FR-1\nfunc _() {}",
            "//ix:implements FR-1\nfunc TestP(t *testing.T) {}",
            "//ix:implements FR-1\ntype (\n\tA int\n\tB int\n)",
            "type ( //ix:implements FR-1\n\tA int\n)",
            "type A struct {\n\t//ix:implements FR-1\n\tlevel int\n}",
            "type A interface {\n\t//ix:implements FR-1\n\tF()\n}",
            "var s = `\n//ix:implements FR-1\n`\nfunc F() {}",
            "//ix:implements oops\nfunc F() {}",
        ] {
            let graph = graph(&format!("package plant\n\n{code}\n"));
            assert_eq!(claims(&graph), [""; 0], "{code}");
        }
        for head in [
            "package plant\n",
            "package plant\n\n//ix:implements FR-1\nimport \"fmt\"\n",
        ] {
            let source = format!("//ix:implements FR-1\n{head}\nfunc F() {{}}\n");
            assert_eq!(claims(&graph(&source)), [""; 0], "{source}");
        }
    }

    #[trace("FR-051-AC-109", "FR-062-AC-25")]
    #[test]
    fn a_part_of_a_line_binds_nothing_and_warns() {
        let source = "package plant\n\n//ix:implements FR-1 and more\nfunc F() {}\n";
        let pattern = Some(json!("//ix:implements ([A-Z]+-[0-9]+)"));
        let part = with(directive_form(), "pattern", pattern);
        let model = json!({"trace_tags": {"implements": [part]}});
        let extraction = extract_file("plant/pump.go", SourceLanguage::Go, source);
        let graph = bind(&extraction, &serde_json::from_value(model).unwrap());
        assert_eq!(claims(&graph), [""; 0]);
        let partial = &graph.partial_syntax_matches;
        assert_eq!(partial.len(), 1, "{partial:?}");
        assert_eq!(partial[0].attribute, "//ix:implements FR-1 and more");
        assert_eq!(partial[0].line, 3);
    }

    #[trace("FR-051-AC-107", "FR-051-AC-108", "FR-051-AC-110")]
    // From a tree to the coverage report: a tagged test backs its row, and each call
    // that binds nothing is a finding there.
    #[test]
    fn a_tagged_test_backs_its_row_and_a_refused_call_is_a_finding() {
        let root = tempfile::tempdir().unwrap();
        let write = |path: &str, text: &str| {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "spec/FR-001.md",
            "---\nid: FR-001\ntype: FR\ntitle: A requirement\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | The system shall do it. | Test (TC-001) |\n",
        );
        write(
            "spec/tests.md",
            "---\nid: TM-001\ntype: TestMatrix\ntitle: Test Matrix\n---\n\n# Test Matrix\n\n## Test Cases\n\n| ID | Traces To | Status |\n|----|-----------|--------|\n| TC-001 | FR-001-AC-1 | ✅ |\n",
        );
        write("vendor/v/v.go", "package v\n");
        let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/iso");
        let registry = Registry::load_module(&module).unwrap();
        let scope = root.path().join("spec");
        let spec = Spec::from_path(&scope);
        let mut model = registry.traceability().cloned().unwrap();
        let form = serde_json::from_value(call_form()).unwrap();
        model.trace_tags.markers.push(form);
        let report = |body: &str| {
            write(
                "pump_test.go",
                &format!(
                    "{}\nfunc help(t *testing.T) {{ ixtrace.Verifies(t, \"TC-001\") }}\n",
                    test(body)
                ),
            );
            let extraction = extract_tree_scoped(root.path(), &[Path::new("spec")], &[]);
            let graph = bind(&extraction, &model);
            compute(&spec, &registry, &graph, &scope).unwrap()
        };
        let backed = report("ixtrace.Verifies(t, \"TC-001\")");
        assert_eq!(backed.totals.backed, 1, "{:?}", backed.unbacked_rows);
        assert_eq!(backed.excluded_source_files, 1);
        let reasons = |report: &quire_rs::coverage::CoverageReport| -> Vec<String> {
            let found = report.diagnostics.iter();
            found
                .filter(|d| {
                    d.path.as_deref() == Some("pump_test.go") && d.reason != "no-symbol-bound"
                })
                .map(|d| format!("{}:{}", d.reason, d.line.unwrap_or_default()))
                .collect()
        };
        assert_eq!(reasons(&backed), ["function-not-evidence:7"]);
        let refused = report("ixtrace.Verifies(t, \"TC-001\", tc.id)");
        assert_eq!(refused.totals.backed, 0);
        assert_eq!(
            reasons(&refused),
            ["marker-id-not-literal:4", "function-not-evidence:7"]
        );
        let found = refused.diagnostics.iter();
        let mut found = found.filter(|d| d.reason == "marker-id-not-literal");
        let message = &found.next().unwrap().message;
        for part in ["TestP", "pump_test.go:4", "tc.id"] {
            assert!(message.contains(part), "{message}");
        }
    }
}
