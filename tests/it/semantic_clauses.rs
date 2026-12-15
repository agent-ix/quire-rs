//! FR-071 clause and operation extraction (TC-1622..TC-1626, TC-1629,
//! TC-1648, TC-1850). Plan-003 Task-019. Oracles: the
//! `quire-fixtures` crate's (PLAT-901) `operations.md`,
//! `operations.expected.json`, `operations-cases.json`,
//! and the `config-version` golden.

use ix_trace_rs::trace;
use proptest::prelude::*;
use quire_rs::semantic::{
    compile_module_schema, extract_clauses, extract_operations, extract_semantic,
    AvailabilityState, BundleIndex, ClausesOutcome, RequiredSections, SemanticContext,
    SemanticExtraction, SemanticSeverity, SEMANTIC_V1_SCHEMA,
};
use quire_rs::Registry;
use serde_json::{json, Value};

fn mapping(name: &str) -> String {
    quire_fixtures::mapping_fixture(name)
}

fn mapping_json(name: &str) -> Value {
    serde_json::from_str(&mapping(name)).unwrap()
}

fn bundle() -> BundleIndex {
    serde_json::from_value(crate::semantic_bundle::config_bundle()).unwrap()
}

fn context(path: &str) -> SemanticContext {
    let registry = Registry::load_module(&quire_fixtures::module_ok_dir()).unwrap();
    let module = registry
        .semantic_module("spec-objects-fixture")
        .unwrap()
        .clone();
    SemanticContext::new(module, path, bundle())
        .with_source_identity("ix://agent-ix/config-service/spec")
}

fn gate(model: &str) -> jsonschema::Validator {
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": format!("https://schemas.agent-ix.org/agent-ix/quire-rs/0.1.0/{model}Gate.json"),
        "$ref": format!("https://schemas.agent-ix.org/semantic-core/{}/{model}.json", quire_rs::semantic::embedded::embedded_semantic_core_version())
    });
    compile_module_schema(
        &schema,
        &|_| None,
        "https://schemas.agent-ix.org/agent-ix/quire-rs/",
    )
    .unwrap()
}

#[trace("FR-071-AC-1")]
// golden clauses, operations, clauseText, and the config-version span.
#[test]
fn golden_operations_and_spans() {
    let raw = mapping("operations.md");
    let expected = mapping_json("operations.expected.json");
    let ctx = context("operations.md");
    let clauses = extract_clauses(&raw, &ctx);
    assert_eq!(
        clauses.availability.state,
        AvailabilityState::Available,
        "{:?}",
        clauses.diagnostics
    );
    assert_eq!(
        serde_json::to_value(clauses.clauses.as_ref().unwrap()).unwrap(),
        expected["clauses"]
    );
    assert_eq!(
        serde_json::to_value(&clauses.clause_text).unwrap(),
        expected["clauseText"]
    );
    let lines: Vec<&str> = raw.split('\n').collect();
    for clause in clauses.clauses.as_ref().unwrap() {
        let span = clause.source_span.as_ref().unwrap();
        let body = &clauses.clause_text[&clause.clause_id];
        assert_eq!(
            lines[span.start_line], body,
            "clauseText equals the fence body byte-for-byte"
        );
        assert!(lines[span.start_line - 1].starts_with("```filament"));
        assert_eq!(lines[span.end_line.unwrap() - 1], "```");
        assert_eq!(span.end_column, Some(4));
    }
    let ops = extract_operations(&raw, &ctx, clauses.clauses.as_ref().unwrap());
    assert_eq!(
        ops.availability.state,
        AvailabilityState::Available,
        "{:?}",
        ops.diagnostics
    );
    assert_eq!(
        serde_json::to_value(ops.operations.as_ref().unwrap()).unwrap(),
        expected["operations"]
    );
    assert_eq!(
        json!({
            "clauses": clauses.availability,
            "operations": ops.availability,
        }),
        expected["availability"]
    );
    let mut diagnostics = clauses.diagnostics.clone();
    diagnostics.extend(ops.diagnostics.iter().cloned());
    assert_eq!(
        serde_json::to_value(&diagnostics).unwrap(),
        expected["diagnostics"]
    );

    // config-version pins the embedded semantic-core: its `ocl` clause is carried.
    let expected = mapping_json("config-version.expected.json");
    let cv = extract_clauses(
        &mapping("config-version.table.md"),
        &context("config-version.table.md"),
    );
    assert_eq!(
        serde_json::to_value(cv.clauses.as_ref().unwrap()).unwrap(),
        expected["clauses"]
    );
    assert_eq!(
        serde_json::to_value(&cv.clause_text).unwrap(),
        expected["clauseText"]
    );
    assert_eq!(
        json!({ "clauses": cv.availability }),
        expected["availability"]
    );
    assert_eq!(
        serde_json::to_value(&cv.diagnostics).unwrap(),
        expected["diagnostics"]
    );
}

fn artifact(invariants: &str, operations: &str) -> String {
    let mut s = String::from("---\nid: FR-901\ntitle: Ops\nobject: entity\n---\n# FR-901\n\n## Properties\n\n| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| id | UUID | 1 | identity |\n\n");
    if !invariants.is_empty() {
        s.push_str("## Invariants\n\n");
        s.push_str(invariants);
        s.push('\n');
    }
    if !operations.is_empty() {
        s.push_str("\n## Operations\n\n");
        s.push_str(operations);
        s.push('\n');
    }
    s
}

fn case_lines(md: &str, needle: &str) -> usize {
    md.split('\n')
        .position(|l| l.starts_with(needle))
        .map(|i| i + 1)
        .unwrap()
}

fn expected_line(md: &str, locus: &str) -> usize {
    match locus {
        "fence" => case_lines(md, "```"),
        "heading" => case_lines(md, "### "),
        "second-clause" | "second-heading" => md
            .split('\n')
            .enumerate()
            .filter(|(_, l)| l.starts_with("### "))
            .nth(1)
            .map(|(i, _)| i + 1)
            .unwrap(),
        "post-line" => case_lines(md, "Post:"),
        "second-occurrence" => case_lines(md, "Clause:"),
        other => panic!("locus {other}"),
    }
}

fn run_case(
    case: &Value,
    ctx: &SemanticContext,
) -> (
    Vec<quire_rs::semantic::SemanticDiagnostic>,
    String,
    ClausesOutcome,
) {
    let invariants = case["invariants"].as_str().unwrap_or("");
    let operations = case["operations"].as_str().unwrap_or("");
    let md = artifact(invariants, operations);
    let clauses = extract_clauses(&md, ctx);
    let mut diagnostics = clauses.diagnostics.clone();
    let ops = extract_operations(&md, ctx, clauses.clauses.as_deref().unwrap_or(&[]));
    diagnostics.extend(ops.diagnostics);
    (diagnostics, md, clauses)
}

/// Assert one case: every recorded diagnostic (code, severity, locus,
/// and `column`/`message` when recorded), and the recorded `clauses`,
/// `clauseText`, and clause availability when present.
fn assert_case(case: &Value) {
    let id = case["id"].as_str().unwrap();
    let (diagnostics, md, clauses) = run_case(case, &context("case.md"));
    for d in case["diagnostics"].as_array().unwrap() {
        let code = d["code"].as_str().unwrap();
        let severity = match d["severity"].as_str().unwrap() {
            "advisory" => SemanticSeverity::Advisory,
            "warning" => SemanticSeverity::Warning,
            _ => SemanticSeverity::Error,
        };
        let line = expected_line(&md, d["locus"].as_str().unwrap());
        assert!(
            diagnostics.iter().any(|x| x.code == code
                && x.severity == severity
                && x.line == Some(line)
                && d["column"]
                    .as_u64()
                    .is_none_or(|c| x.column == Some(c as usize))
                && d["message"].as_str().is_none_or(|m| x.message == m)),
            "{id}: expected {d} at {line}; got {diagnostics:?}"
        );
    }
    if let Some(want) = case.get("clauses") {
        let got: Vec<Value> = clauses
            .clauses
            .iter()
            .flatten()
            .map(|c| json!({ "language": c.language, "clauseId": c.clause_id }))
            .collect();
        assert_eq!(&Value::Array(got), want, "{id}");
    }
    if let Some(want) = case.get("clauseText") {
        assert_eq!(
            &serde_json::to_value(&clauses.clause_text).unwrap(),
            want,
            "{id}"
        );
    }
    if let Some(want) = case["availability"].get("clauses") {
        let got = serde_json::to_value(&clauses.availability).unwrap();
        let Some(loci) = want.get("reasonLoci") else {
            assert_eq!(got, *want, "{id}");
            return;
        };
        assert!(
            want.get("reason").is_none(),
            "{id}: reason beside reasonLoci"
        );
        // The expected loci resolve to lines of the case's artifact; the
        // engine's `entry-errors` reason lists the lines it found.
        let resolved: Vec<String> = loci
            .as_array()
            .unwrap()
            .iter()
            .map(|locus| expected_line(&md, locus.as_str().unwrap()).to_string())
            .collect();
        assert_eq!(
            got["reason"],
            format!("entry-errors: lines {}", resolved.join(", ")),
            "{id}"
        );
        for key in ["state", "lossy"] {
            assert_eq!(got[key], want[key], "{id}: {key}");
        }
    }
}

fn cases(prefix: &str) -> Vec<Value> {
    mapping_json("operations-cases.json")["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["id"].as_str().unwrap().starts_with(prefix))
        .cloned()
        .collect()
}

#[trace("FR-071-AC-2")]
// the six language cases, `fence-ocl-carried` included; `filament` yields no
// advisory.
#[test]
fn language_cases() {
    let fence = cases("fence-");
    assert_eq!(fence.len(), 6);
    for case in &fence {
        assert_case(case);
    }
    let (diagnostics, _, _) = run_case(
        &json!({ "id": "quire", "invariants": "### immutable\n\n```filament\nx\n```\n" }),
        &context("case.md"),
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    // carried languages are lossy but available
    let md = artifact("### immutable\n\n```fretish\nx\n```\n", "");
    let out = extract_clauses(&md, &context("f.md"));
    assert_eq!(out.availability.state, AvailabilityState::Available);
    assert!(out.availability.lossy);
}

#[trace("FR-071-AC-8")]
// `filament` is the only checked language; `ocl` is carried unchecked under
// the embedded semantic-core.
#[test]
fn filament_is_checked_and_ocl_is_carried() {
    let ctx = context("q.md");
    let md = artifact("### placed\n\n```filament\nx\n```\n", "");
    let out = extract_clauses(&md, &ctx);
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert_eq!(out.availability.state, AvailabilityState::Available);
    assert!(!out.availability.lossy);
    assert_eq!(out.clauses.as_ref().unwrap()[0].language, "filament");

    let md = artifact("### placed\n\n```ocl\nx\n```\n", "");
    let out = extract_clauses(&md, &ctx);
    let fence = case_lines(&md, "```ocl");
    assert_eq!(
        out.diagnostics
            .iter()
            .map(|d| (d.code.as_str(), d.severity, d.line))
            .collect::<Vec<_>>(),
        [(
            "semantic.clause-language-unchecked",
            SemanticSeverity::Advisory,
            Some(fence)
        )]
    );
    assert_eq!(out.availability.state, AvailabilityState::Available);
    assert!(out.availability.lossy);
    assert_eq!(out.clauses.as_ref().unwrap()[0].language, "ocl");
    assert_eq!(out.clause_text["placed"], "x");

    let carried = extract_clauses(&md, &context("q.md"));
    assert_eq!(carried.diagnostics, out.diagnostics);
    assert_eq!(carried.availability, out.availability);
}

#[trace("FR-071-AC-5", "FR-071-AC-8", "FR-072-AC-8")]
#[test]
fn clause_language_agrees_with_embedded_and_output_schemas() {
    let embedded = gate("ClauseRef");
    let mut output: Value = serde_json::from_str(quire_rs::semantic::SEMANTIC_V1_SCHEMA).unwrap();
    output["$ref"] = json!("#/$defs/clauseRef");
    // The envelope's required fields do not apply to this selected definition.
    output.as_object_mut().unwrap().remove("required");
    output
        .as_object_mut()
        .unwrap()
        .remove("additionalProperties");
    let output = compile_module_schema(
        &output,
        &|_| None,
        "https://agent-ix.github.io/quire-rs/schemas/output/",
    )
    .unwrap();
    for (language, accepted) in [
        ("filament", true),
        ("ocl", true),
        ("sysml", true),
        ("fretish", true),
        ("acme:Filament_1", true),
        ("quire", false),
        ("fsl", false),
        ("Filament", false),
        ("QUIRE", false),
        ("", false),
        ("tla", false),
    ] {
        let reference = json!({"language": language, "clauseId": "ready"});
        assert_eq!(
            embedded.is_valid(&reference),
            accepted,
            "embedded: {language}"
        );
        assert_eq!(output.is_valid(&reference), accepted, "output: {language}");
    }
}

#[trace("FR-071-AC-2", "FR-071-AC-5", "FR-071-AC-8")]
#[test]
fn old_language_and_aliases_refuse_the_whole_clause_array() {
    for language in ["quire", "fsl", "Filament", "QUIRE", "tla"] {
        for mixed in [false, true] {
            let valid = if mixed {
                "### ready\n\n```filament\nx\n```\n\n"
            } else {
                ""
            };
            let md = artifact(&format!("{valid}### old\n\n```{language}\ny\n```\n"), "");
            let out = extract_clauses(&md, &context("old.md"));
            assert_eq!(out.availability.state, AvailabilityState::Unavailable);
            assert!(out.clauses.is_none(), "{language}, mixed={mixed}");
            assert!(out.clause_text.is_empty());
            assert_eq!(out.diagnostics.len(), 1, "{:?}", out.diagnostics);
            assert_eq!(out.diagnostics[0].code, "semantic.clause-language-invalid");
            assert_eq!(out.diagnostics[0].severity, SemanticSeverity::Error);
            assert_eq!(
                out.diagnostics[0].line,
                Some(case_lines(&md, &format!("```{language}")))
            );
        }
    }
}

#[trace("FR-071-AC-8", "FR-010-AC-8")]
#[test]
fn carried_languages_and_arbitrary_query_tags_keep_their_meaning() {
    for language in ["ocl", "sysml", "fretish", "acme:Filament_1", "quire:legacy"] {
        let md = artifact(&format!("### ready\n\n```{language}\nx\n```\n"), "");
        let out = extract_clauses(&md, &context("carried.md"));
        assert_eq!(out.availability.state, AvailabilityState::Available);
        assert!(out.availability.lossy);
        assert_eq!(out.clauses.unwrap()[0].language, language);
        assert_eq!(out.clause_text["ready"], "x");
        assert_eq!(out.diagnostics.len(), 1);
        assert_eq!(
            out.diagnostics[0].code,
            "semantic.clause-language-unchecked"
        );
    }
    let raw = "```quire\nold query\n```\n```filament\nnew query\n```\n";
    let old = quire_rs::query::diagrams_from_content(raw, Some("quire"));
    let new = quire_rs::query::diagrams_from_content(raw, Some("filament"));
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].source, "old query");
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].source, "new query");
    assert_eq!(quire_rs::query::diagrams_from_content(raw, None).len(), 2);
}

#[trace("FR-071-AC-3")]
// structural cases: duplicate id, non-identifier, inline+external, ownerless
// fence, bodiless heading, two fences, unterminated, external-only.
#[test]
fn structural_cases() {
    for id in [
        "duplicate-clause-id",
        "clause-id-not-identifier",
        "inline-and-external",
    ] {
        let case = cases(id)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("{id}"));
        assert_case(&case);
    }
    let ctx = context("s.md");
    let ownerless = artifact("```ocl\nx\n```\n", "");
    let out = extract_clauses(&ownerless, &ctx);
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "semantic.clause-without-id"
                && d.line == Some(case_lines(&ownerless, "```"))),
        "{:?}",
        out.diagnostics
    );
    let bodiless = artifact("### immutable\n\nprose only\n", "");
    let out = extract_clauses(&bodiless, &ctx);
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "semantic.clause-missing-body"
                && d.line == Some(case_lines(&bodiless, "### "))),
        "{:?}",
        out.diagnostics
    );
    let two = artifact("### immutable\n\n```ocl\na\n```\n\n```ocl\nb\n```\n", "");
    let out = extract_clauses(&two, &ctx);
    let second = two
        .split('\n')
        .enumerate()
        .filter(|(_, l)| l.starts_with("```ocl"))
        .nth(1)
        .unwrap()
        .0
        + 1;
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "semantic.clause-multiple-bodies" && d.line == Some(second)),
        "{:?}",
        out.diagnostics
    );
    let open = artifact("### immutable\n\n```ocl\nnever closed\n", "");
    let out = extract_clauses(&open, &ctx);
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "semantic.clause-fence-unterminated"),
        "{:?}",
        out.diagnostics
    );
    let external = artifact("### immutable\n\nClause: ./clauses.md#immutable\n", "");
    let out = extract_clauses(&external, &ctx);
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code == "semantic.clause-external-unsupported"
                && d.severity == SemanticSeverity::Advisory),
        "{:?}",
        out.diagnostics
    );
    assert_eq!(
        out.clauses.as_ref().map(Vec::len),
        Some(0),
        "no entry, file never read"
    );
    // A deeper heading belongs to its clause and does not split it.
    let nested = artifact("### immutable\n\n#### note\n\n```ocl\nx\n```\n", "");
    let out = extract_clauses(&nested, &ctx);
    assert_eq!(
        out.clauses.as_ref().map(Vec::len),
        Some(1),
        "{:?}",
        out.diagnostics
    );
}

#[trace("FR-071-AC-4")]
// operations: dangling post, duplicate operation, non-identifier heading,
// Pre lists, no-table params.
#[test]
fn operation_cases() {
    for id in ["dangling-post", "duplicate-operation"] {
        let case = cases(id)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("{id}"));
        assert_case(&case);
    }
    let ctx = context("o.md");
    let md = artifact(
        "### a\n\n```ocl\nx\n```\n\n### b\n\n```ocl\ny\n```\n",
        "### not-ok\n\nReturns: String[1]\n\n### fine\n\nPre: a, b\n",
    );
    let clauses = extract_clauses(&md, &ctx);
    let ops = extract_operations(&md, &ctx, clauses.clauses.as_ref().unwrap());
    assert!(
        ops.diagnostics
            .iter()
            .any(|d| d.code == "semantic.operation-name-not-identifier"
                && d.line == Some(case_lines(&md, "### not-ok"))),
        "{:?}",
        ops.diagnostics
    );
    assert_eq!(
        ops.availability.state,
        AvailabilityState::Unavailable,
        "one erroring operation makes the kind unavailable"
    );
    let md = artifact(
        "### a\n\n```ocl\nx\n```\n\n### b\n\n```ocl\ny\n```\n",
        "### fine\n\nPre: a, b\nPost: b\n",
    );
    let clauses = extract_clauses(&md, &ctx);
    let ops = extract_operations(&md, &ctx, clauses.clauses.as_ref().unwrap());
    let op = &ops
        .operations
        .as_ref()
        .unwrap_or_else(|| panic!("{:?}", ops.diagnostics))[0];
    assert_eq!(op.params.len(), 0);
    assert_eq!(
        op.pre
            .iter()
            .map(|c| c.clause_id.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(op.pre[0].language, "ocl");
    assert!(op.pre[0].source_span.is_none());
    assert!(op.returns.is_none());
    // A unit on Returns is refused.
    let md = artifact("", "### op\n\nReturns: Duration [ms][1]\n");
    let ops = extract_operations(&md, &ctx, &[]);
    assert!(
        ops.diagnostics
            .iter()
            .any(|d| d.code == "agent-ix.semantic-core.UNIT_ON_RETURNS"),
        "{:?}",
        ops.diagnostics
    );
}

#[trace("FR-071-AC-5")]
// produced entries validate; absent sections are not_applicable; one
// erroring entry makes the kind unavailable with no partial array.
#[test]
fn validation_and_states() {
    let raw = mapping("operations.md");
    let ctx = context("operations.md");
    let clauses = extract_clauses(&raw, &ctx);
    let clause_gate = gate("ClauseRef");
    for c in clauses.clauses.as_ref().unwrap() {
        assert!(
            clause_gate.is_valid(&serde_json::to_value(c).unwrap()),
            "{c:?}"
        );
    }
    let ops = extract_operations(&raw, &ctx, clauses.clauses.as_ref().unwrap());
    let op_gate = gate("OperationDecl");
    for o in ops.operations.as_ref().unwrap() {
        assert!(op_gate.is_valid(&serde_json::to_value(o).unwrap()), "{o:?}");
    }
    let none = artifact("", "");
    assert_eq!(
        extract_clauses(&none, &ctx).availability.state,
        AvailabilityState::NotApplicable
    );
    assert_eq!(
        extract_operations(&none, &ctx, &[]).availability.state,
        AvailabilityState::NotApplicable
    );
    let mixed = artifact(
        "### ok\n\n```ocl\nx\n```\n\n### bad\n\n```tla\ny\n```\n",
        "",
    );
    let out = extract_clauses(&mixed, &ctx);
    assert_eq!(out.availability.state, AvailabilityState::Unavailable);
    assert!(out
        .availability
        .reason
        .as_ref()
        .unwrap()
        .starts_with("entry-errors"));
    assert!(out.clauses.is_none());
    assert!(out.clause_text.is_empty());
}

#[trace("FR-071-AC-7")]
// defaulted vs supplied source identity.
#[test]
fn source_identity_default() {
    let raw = mapping("operations.md");
    let registry = Registry::load_module(&quire_fixtures::module_ok_dir()).unwrap();
    let module = registry
        .semantic_module("spec-objects-fixture")
        .unwrap()
        .clone();
    let ctx = SemanticContext::new(module.clone(), "operations.md", bundle())
        .with_scope("config-service");
    let out = extract_clauses(&raw, &ctx);
    let span = out.clauses.as_ref().unwrap()[0]
        .source_span
        .as_ref()
        .unwrap();
    assert_eq!(span.source_identity, "ix://local/config-service/spec");
    assert_eq!(
        out.diagnostics
            .iter()
            .filter(|d| d.code == "semantic.source-identity-defaulted")
            .count(),
        1
    );
    let ctx = SemanticContext::new(module, "operations.md", bundle())
        .with_source_identity("ix://agent-ix/config-service/spec");
    let out = extract_clauses(&raw, &ctx);
    assert_eq!(
        out.clauses.as_ref().unwrap()[0]
            .source_span
            .as_ref()
            .unwrap()
            .source_identity,
        "ix://agent-ix/config-service/spec"
    );
    assert!(out
        .diagnostics
        .iter()
        .all(|d| d.code != "semantic.source-identity-defaulted"));
}

fn body_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z0-9 (),.:=<>@'-]{0,40}",
        "[a-zA-Z0-9 ]{0,10}`[a-zA-Z0-9 ]{0,10}",
        "[a-zA-Z0-9 ]{0,10}\r\n[a-zA-Z0-9 ]{0,10}",
        "[a-zA-Z0-9 ]{0,5}\n``\n[a-zA-Z0-9 ]{0,5}",
        "\\PC{0,30}",
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]
    #[trace("FR-071-AC-6")]
    // generated bodies round-trip byte-for-byte with spans on the fences.
    #[test]
    fn fence_bodies_round_trip(body in body_strategy(), tilde in any::<bool>(), extra in 0usize..3, checked in any::<bool>()) {
        // A body that could close the fence is escaped by using a longer fence.
        let fence_char = if tilde { "~" } else { "`" };
        let fence = fence_char.repeat(3 + extra);
        let language = if checked { "filament" } else { "ocl" };
        let md = format!("---\nid: X\nobject: entity\n---\n## Invariants\n\n### inv\n\n{fence}{language}\n{body}\n{fence}\n");
        let ctx = context("p.md");
        let out = extract_clauses(&md, &ctx);
        // The body may itself contain a closing run; then the fence closes
        // early and the rest is outside — still a well-formed outcome.
        if let Some(clauses) = &out.clauses {
            let clause = &clauses[0];
            let span = clause.source_span.as_ref().unwrap();
            let lines: Vec<&str> = md.split('\n').collect();
            prop_assert!(lines[span.start_line - 1].starts_with(&fence));
            let close = span.end_line.unwrap();
            prop_assert!(lines[close - 1].trim_end_matches('\r').chars().all(|c| c.to_string() == fence_char));
            let expected_body = lines[span.start_line..close - 1].join("\n");
            prop_assert_eq!(&out.clause_text["inv"], &expected_body);
            prop_assert_eq!(span.end_column, Some(lines[close - 1].trim_end_matches('\r').len() + 1));
        } else {
            prop_assert!(out.diagnostics.iter().any(|d| d.is_error()), "{:?}", out.diagnostics);
        }
    }
}

// PLAT-175: each operation parameter and `Returns:` line carries its source
// locus, beside the byte-identical OperationDecl.
#[test]
fn operation_params_and_returns_carry_source_loci() {
    let raw = mapping("operations.md");
    let ctx = context("operations.md");
    let clauses = extract_clauses(&raw, &ctx);
    let ops = extract_operations(&raw, &ctx, clauses.clauses.as_ref().unwrap());
    let decls = ops.operations.as_ref().unwrap();
    assert_eq!(ops.sources.len(), decls.len());
    let lines: Vec<&str> = raw.split('\n').collect();
    let mut seen_param = false;
    let mut seen_returns = false;
    for (decl, src) in decls.iter().zip(&ops.sources) {
        assert_eq!(src.name, decl.name);
        assert_eq!(src.params.len(), decl.params.len());
        for (param, locus) in decl.params.iter().zip(&src.params) {
            let text = lines[locus.start_line - 1];
            assert!(
                text.starts_with('|') && text.contains(&param.name),
                "{text}"
            );
            seen_param = true;
        }
        assert_eq!(src.returns.is_some(), decl.returns.is_some());
        if let Some(locus) = &src.returns {
            assert!(lines[locus.start_line - 1].trim().starts_with("Returns:"));
            seen_returns = true;
        }
    }
    assert!(seen_param && seen_returns);
}

#[trace("FR-071-AC-15")]
#[test]
fn operation_failure_preserves_the_authored_type_and_span() {
    let ctx = context("operations.md");
    let raw = artifact(
        "",
        "### retry\n\n  Fails: \tMissingFailure  \r\n\n### finish\n\n```text\nFails: Example\n```\n",
    );
    let line = case_lines(&raw, "  Fails:");
    let extraction = extract_semantic(&raw, &ctx, &RequiredSections::default());
    let operations = extraction.operations.as_ref().expect("operations extract");
    let failure = operations[0].fails.as_ref().expect("authored Fails row");
    assert_eq!(failure.type_name, "MissingFailure");
    assert_eq!(failure.source_span.start_line, line);
    assert_eq!(failure.source_span.start_column, 11);
    assert_eq!(failure.source_span.end_column, Some(25));
    assert!(operations[1].fails.is_none(), "fenced examples are ignored");

    let output = serde_json::to_value(&extraction).unwrap();
    assert_eq!(
        output["operations"][0]["fails"],
        json!({
            "typeName": "MissingFailure",
            "sourceSpan": {
                "sourceIdentity": "ix://agent-ix/config-service/spec",
                "path": "operations.md",
                "startLine": line,
                "startColumn": 11,
                "endLine": line,
                "endColumn": 25,
            }
        })
    );
    assert!(output["operations"][1].get("fails").is_none());
    let schema = compile_module_schema(
        &serde_json::from_str(SEMANTIC_V1_SCHEMA).unwrap(),
        &|_| None,
        "https://agent-ix.github.io/quire-rs/schemas/output/",
    )
    .unwrap();
    assert!(schema.is_valid(&output), "{output}");
    let decoded: SemanticExtraction = serde_json::from_value(output.clone()).unwrap();
    assert_eq!(decoded.operations, extraction.operations);

    let declaration = extraction.declaration_record().unwrap();
    let gate = gate("OperationDecl");
    for operation in declaration["operations"].as_array().unwrap() {
        assert!(operation.get("fails").is_none(), "{operation}");
        assert!(gate.is_valid(operation), "{operation}");
    }
    let mut unexpected = output;
    unexpected["operations"][0]["extra"] = json!(true);
    assert!(!schema.is_valid(&unexpected));
    assert!(serde_json::from_value::<SemanticExtraction>(unexpected).is_err());
}

#[trace("FR-071-AC-16")]
#[test]
fn invalid_and_duplicate_operation_failures_withhold_the_section() {
    let ctx = context("operations.md");
    for (rows, needle, code) in [
        ("Fails: \n", "Fails: ", "semantic.invalid-fails"),
        ("Fails: A, B\n", "Fails: A, B", "semantic.invalid-fails"),
        (
            "Fails: A\nFails: B\n",
            "Fails: B",
            "semantic.duplicate-operation-line",
        ),
    ] {
        let raw = artifact("", &format!("### healthy\n\n### invalid\n\n{rows}"));
        let out = extract_operations(&raw, &ctx, &[]);
        assert_eq!(out.availability.state, AvailabilityState::Unavailable);
        assert!(out.operations.is_none(), "{rows}");
        assert_eq!(out.diagnostics.len(), 1, "{:?}", out.diagnostics);
        assert_eq!(out.diagnostics[0].code, code);
        assert_eq!(out.diagnostics[0].line, Some(case_lines(&raw, needle)));
    }
}

#[test]
#[should_panic(expected = "reason beside reasonLoci")]
fn reason_beside_reason_loci_is_refused() {
    let mut case = cases("fence-no-language").remove(0);
    case["availability"]["clauses"]["reason"] = json!("entry-errors: lines 3");
    assert_case(&case);
}

#[trace("FR-070-AC-11")]
// A `Clock` parameter and result lower to the native identity and validate.
#[test]
fn clock_operation_params_and_returns_extract() {
    let ctx = context("o.md");
    let md = artifact(
        "",
        "### now\n\n| Param | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| at | Clock | 1 | |\n\nReturns: Clock[1]\n",
    );
    let ops = extract_operations(&md, &ctx, &[]);
    let op = &ops
        .operations
        .as_ref()
        .unwrap_or_else(|| panic!("{:?}", ops.diagnostics))[0];
    let native = serde_json::to_value(&op.params[0].type_ref.target).unwrap();
    assert_eq!(
        native,
        json!({ "kind": "SemanticId", "value": "ix://quire/native/Clock" })
    );
    assert_eq!(
        serde_json::to_value(&op.returns.as_ref().unwrap().target).unwrap(),
        native
    );
}
