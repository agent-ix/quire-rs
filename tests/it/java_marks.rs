//! The annotation marks of Java (FR-051-AC-101).

use ix_trace_rs::trace;
use quire_rs::traceability::TraceabilityModel;
use serde_json::{json, Value};

/// The form that a module declares for the mark `name`.
fn form(name: &str) -> Value {
    let id =
        "[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*";
    let ids = format!(r#""{id}"(?:\s*,\s*"{id}")*"#);
    json!({"name": format!("java-{name}"), "language": "java", "syntax": "java_annotation",
        "pattern": format!(
            r#"\A@(?:marks\.)?{name}\s*\(\s*(?:\{{\s*)?({ids})(?:\s*,?\s*\}})?\s*\)\z"#),
        "template": format!("@{name}({{ {{ids}} }})")})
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

#[trace("FR-051-AC-101")]
#[test]
fn an_annotation_form_loads_for_java_only_and_java_takes_no_other() {
    for section in ["markers", "implements"] {
        load(section, form("Trace")).expect("a Java annotation form loads");
        for language in [
            "rust",
            "python",
            "typescript",
            "c",
            "cpp",
            "shell",
            "ada",
            "csharp",
        ] {
            let mut other = form("Trace");
            other["language"] = json!(language);
            let error = load(section, other).expect_err(language);
            assert!(error.contains("java-Trace"), "{error}");
        }
        for syntax in [
            Some("comment"),
            Some("csharp_attribute"),
            Some("c_macro"),
            None,
        ] {
            let mut other = form("Trace");
            match syntax {
                Some(syntax) => other["syntax"] = json!(syntax),
                None => drop(other.as_object_mut().unwrap().remove("syntax")),
            }
            let error = load(section, other).expect_err("no annotation form");
            assert!(error.contains("java-Trace"), "{syntax:?}: {error}");
        }
    }
}

#[cfg(feature = "java-symbols")]
mod with_adapter {
    use quire_rs::symbols::extract_file;
    use quire_rs::symbols::trace::{bind, SymbolGraph};
    use quire_rs::traceability::SourceLanguage;

    use super::*;

    fn graph(source: &str) -> SymbolGraph {
        let extraction = extract_file("src/P.java", SourceLanguage::Java, source);
        assert_eq!(extraction.unread_sources(), [], "{source}");
        let model = json!({"trace_tags": {
            "markers": [form("Trace")], "implements": [form("Implements")]}});
        bind(&extraction, &serde_json::from_value(model).unwrap())
    }

    /// Each claim as `<relation> <symbol> <id>`.
    fn claims(source: &str) -> Vec<String> {
        let graph = graph(source);
        let tests = graph.verifies.iter();
        let code = graph.implements.iter();
        let mut claims: Vec<String> = tests
            .map(|claim| format!("T {} {}", claim.symbol, claim.trace_id))
            .chain(code.map(|claim| format!("I {} {}", claim.symbol, claim.trace_id)))
            .collect();
        claims.sort();
        claims
    }

    #[trace("FR-051-AC-101")]
    #[test]
    fn a_mark_binds_the_declaration_that_holds_it() {
        for (code, name) in [
            ("@Implements(\"FR-1\") class Q { void m() { } }", "Q"),
            ("@Implements(\"FR-1\") interface Q { void m(); }", "Q"),
            ("@Implements(\"FR-1\") enum Q { A }", "Q"),
            ("@Implements(\"FR-1\") record Q(int a) { }", "Q"),
            ("@Implements(\"FR-1\") Q() { }", "Q"),
            ("@Deprecated @Implements(\"FR-1\") public void q() { }", "q"),
            (
                "public @marks.Implements( { \"FR-1\", } ) void q() { }",
                "q",
            ),
            ("@Implements(\"FR-1\") /* why */ // so\n void q() { }", "q"),
        ] {
            // A constructor has the name of its class.
            let source = if code.contains("Q()") {
                format!("class Q {{ {code} }}\n")
            } else {
                format!("class P {{ {code} void other() {{ }} }}\n")
            };
            let holder = if code.contains("Q()") { "Q" } else { "P" };
            assert_eq!(
                claims(&source),
                [format!("I {holder}.{name} FR-1")],
                "{code}"
            );
        }
        let test = "class P {\n@Trace({\"FR-1\",\n \"FR-2\"})\n@Test void t() { }\n@Trace(\"FR-3\") @Test void u() { }\n}\n";
        assert_eq!(claims(test), ["T P.t FR-1", "T P.t FR-2", "T P.u FR-3"]);
        let class = "@Test class P { @Trace(\"FR-1\") public void t() { } }\n";
        assert_eq!(claims(class), ["T P.t FR-1"]);
    }

    #[trace("FR-051-AC-101")]
    #[test]
    fn a_mark_of_the_other_relation_binds_nothing() {
        for source in [
            "class P { @Trace(\"FR-1\") void m() { } }\n",
            "@Trace(\"FR-1\") class P { @Test void t() { } }\n",
            "class P { @Test @Implements(\"FR-1\") void t() { } }\n",
        ] {
            assert_eq!(claims(source), [""; 0], "{source}");
        }
    }

    #[trace("FR-051-AC-101")]
    #[test]
    fn a_malformed_mark_binds_nothing() {
        for arguments in [
            "",
            "()",
            "({})",
            "(\"\")",
            "(\"oops\")",
            "({\"FR-1\", \"\"})",
            "(value = \"FR-1\")",
            "(operationName = \"FR-1\")",
            "(ID)",
            "(FR.class)",
            "(\"FR-1\" + \"\")",
            "({\"FR-1\", ID})",
            "((\"FR-1\"))",
            "(\"\"\"\nFR-1\"\"\")",
            "(\"\"\"\n  FR-1\n  \"\"\")",
            "({\"FR-1\", \"\"\"\nFR-2\"\"\"})",
            "(\"FR\\u002d1\")",
            "(\" FR-1\")",
            "(\"FR-1\" /* why */)",
        ] {
            let test = format!("class P {{ @Test @Trace{arguments} void t() {{ }} }}\n");
            assert_eq!(claims(&test), [""; 0], "{test}");
            let code = format!("class P {{ @Implements{arguments} void m() {{ }} }}\n");
            assert_eq!(claims(&code), [""; 0], "{code}");
        }
    }

    #[trace("FR-051-AC-101")]
    #[test]
    fn the_same_text_elsewhere_binds_nothing() {
        for body in [
            "// @MARK\n void m() { }",
            "/** @MARK */ void m() { }",
            "void m() { } // @MARK",
            "void m() { /* @MARK */ }",
            "String s = \"@MARK2\"; void m() { }",
            "String s = \"\"\"\n@MARK\n\"\"\"; void m() { }",
            "@Marks({@MARK}) void m() { }",
            "@Tag(\"@MARK2\") void m() { }",
            "@Tag(\"FR-1\") void m() { }",
            "@Other.Mark(\"FR-1\") void m() { }",
            "@MARK int level; void m() { }",
            "void m(@MARK int level) { }",
            "void m() { @MARK int level = 1; }",
            "void m() { go((@MARK int a) -> a); }",
            "<T> @MARK String m() { return null; }",
            "void m() throws @MARK Error { }",
        ] {
            for (mark, test) in [("Implements", ""), ("Trace", "@Test ")] {
                let body = body
                    .replace("MARK2", &format!("{mark}(\\\"FR-1\\\")"))
                    .replace("MARK", &format!("{mark}(\"FR-1\")"));
                let source = format!("class P {{\n {test}{body}\n}}\n");
                assert_eq!(claims(&source), [""; 0], "{source}");
            }
        }
        for source in [
            "enum P { @Implements(\"FR-1\") A }\n",
            "record P(@Implements(\"FR-1\") int a) { }\n",
            "@Implements(\"FR-1\") package a;\nclass P { }\n",
        ] {
            assert_eq!(claims(source), [""; 0], "{source}");
        }
    }

    #[trace("FR-051-AC-101", "FR-062-AC-25")]
    #[test]
    fn a_part_of_an_annotation_binds_nothing_and_warns() {
        let extraction = extract_file(
            "src/P.java",
            SourceLanguage::Java,
            "class P { @Implements(\"FR-1\") void m() { } }\n",
        );
        let mut part = form("Implements");
        part["pattern"] = json!(r#"Implements\("([A-Z]+-[0-9]+)""#);
        let model = json!({"trace_tags": {"implements": [part]}});
        let graph = bind(&extraction, &serde_json::from_value(model).unwrap());
        assert!(graph.implements.is_empty());
        let reasons = format!("{:?}", graph.diagnostics);
        assert!(
            reasons.contains("partial-implements-syntax-match"),
            "{reasons}"
        );
    }
}
