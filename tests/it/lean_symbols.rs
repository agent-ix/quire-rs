use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::corpus::{walk::load_repo, CorpusMember, Spec};
use quire_rs::coverage::{compute, resolve_formalizes};
use quire_rs::symbols::trace::{bind, FormalizesFindingKind};
use quire_rs::symbols::trace_search::{language_confidence, search, Confidence, Query};
use quire_rs::symbols::{extract_file, extract_tree, SymbolKind};
use quire_rs::traceability::{SourceLanguage, TraceabilityModel};
use quire_rs::Registry;

const LEAN_FORM: &str = r#"
trace_tags:
  formalizes:
  - name: lean-formalizes-comment
    language: lean
    syntax: comment
    pattern: '^--\s*formalizes:\s*(.*)$'
"#;

fn registry() -> Registry {
    let module = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/traceability/obligations-catalog");
    Registry::load_module(&module).expect("fixture module")
}

fn model(registry: &Registry) -> TraceabilityModel {
    let mut model = registry.traceability().cloned().expect("fixture model");
    let lean: TraceabilityModel = serde_yaml::from_str(LEAN_FORM).expect("Lean marker form");
    model.trace_tags.formalizes = lean.trace_tags.formalizes;
    assert!(model.validate().is_empty());
    model
}

fn write(root: &Path, path: &str, body: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
    fs::write(path, body).expect("write fixture");
}

fn requirement(id: &str) -> String {
    format!(
        "---\nid: {id}\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n\
         |----|----------|--------------|\n\
         | FR-001-AC-1 | The system SHALL report a fact. | Test |\n"
    )
}

#[trace("FR-051-AC-58", "FR-077-AC-5")]
#[test]
fn theorem_identity_uses_explicit_namespaces_and_module_visibility() {
    let path = "different/SourceFile.lean";
    let source = r#"module
theorem hidden : True := True.intro
namespace Example.«a.b»
public section
section Local.Scope
theorem «α proof» : True := True.intro
private theorem privateProof : True := True.intro
end Scope
end Local
end
theorem hiddenAfter : True := True.intro
@[simp] public theorem A.named : True := True.intro
public theorem _root_.Global : True := True.intro
example : True := True.intro
def foo := "theorem InAString : True"
axiom missingProof : True
/- theorem InAComment : True -/
end «a.b»
end Example
namespace UntilEof
public theorem final : True := True.intro
"#;
    let extraction = extract_file(path, SourceLanguage::Lean, source);
    assert!(
        extraction.diagnostics.is_empty(),
        "{:?}",
        extraction.diagnostics
    );
    let names: Vec<_> = extraction
        .symbols
        .iter()
        .map(|s| s.qualified_name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Example.«a.b».«α proof»",
            "Example.«a.b».A.named",
            "Global",
            "UntilEof.final"
        ]
    );
    assert!(extraction.symbols.iter().all(|s| {
        s.kind == SymbolKind::Declaration && s.id == format!("lean:{path}::{}", s.qualified_name)
    }));
    assert_eq!(extraction.symbols[0].bare_name(), "«α proof»");
    assert_eq!(extraction.symbols[0].line, 6);
    assert_eq!(extraction.symbols[1].column, 16);
    assert_eq!(extraction.symbols[1].leading_line, 12);
    let reformatted = extract_file(path, SourceLanguage::Lean, &format!("\n\n{source}"));
    assert_eq!(extraction.symbols[0].id, reformatted.symbols[0].id);
    assert_eq!(reformatted.symbols[0].line, 8);
    assert_eq!(
        serde_json::to_string(&SourceLanguage::Lean).expect("language"),
        "\"lean\""
    );
    assert_eq!(language_confidence("lean"), Confidence::Structural);
}

#[trace("FR-051-AC-59")]
#[test]
fn declaration_errors_are_local_and_body_errors_keep_the_symbol() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        dir.path(),
        "Broken.lean",
        "namespace A\n-- formalizes: FR-001-AC-1\ntheorem bad (h : ) : True := True.intro\nend A\n",
    );
    write(
        dir.path(),
        "Scope.lean",
        "namespace A\ntheorem bad : True := True.intro\nend B\n",
    );
    write(
        dir.path(),
        "Healthy.lean",
        "-- formalizes: FR-001-AC-1\ntheorem good : True := True.intro\n",
    );
    write(
        dir.path(),
        "ProofBody.lean",
        "theorem partialProof : True := by\n  exact (True.intro + )\n",
    );
    let extraction = extract_tree(dir.path());
    let symbols: Vec<_> = extraction
        .symbols
        .iter()
        .map(|symbol| symbol.qualified_name.as_str())
        .collect();
    assert_eq!(symbols, ["good", "partialProof"]);
    let messages: Vec<_> = extraction
        .diagnostics
        .iter()
        .map(|d| (d.path.as_str(), d.reason.as_str()))
        .collect();
    assert_eq!(messages.len(), 2);
    assert!(
        messages[0].0 == "Broken.lean" && messages[0].1.contains("line 3"),
        "{messages:?}"
    );
    assert!(
        messages[1].0 == "Scope.lean" && messages[1].1.contains("line 3"),
        "{messages:?}"
    );
    let graph = bind(&extraction, &model(&registry()));
    assert_eq!(graph.formalizes.len(), 1);
    assert_eq!(graph.formalizes[0].symbol, "good");
    assert!(graph.formalizes_findings.is_empty());
}

#[trace("FR-051-AC-58", "FR-051-AC-59")]
#[test]
fn named_public_sections_recover_only_grammar_recognized_headers() {
    let source = r#"module
public section Visible.Name
theorem dotted : True := True.intro
end Name
theorem outer : True := True.intro
end Visible
theorem hidden : True := True.intro
@[expose] public section «local name»
theorem localPublic : True := True.intro
end «local name»
theorem hiddenAfter : True := True.intro
public section Simple
theorem simple : True := True.intro
end Simple
"#;
    let extraction = extract_file("Public.lean", SourceLanguage::Lean, source);
    assert!(
        extraction.diagnostics.is_empty(),
        "{:?}",
        extraction.diagnostics
    );
    let symbols: Vec<_> = extraction
        .symbols
        .iter()
        .map(|symbol| (symbol.qualified_name.as_str(), symbol.line))
        .collect();
    assert_eq!(
        symbols,
        [
            ("dotted", 3),
            ("outer", 5),
            ("localPublic", 9),
            ("simple", 13)
        ]
    );
    for malformed in [
        "module\npublic section Visible.Name\ntheorem malformed (h : ) : True := True.intro\n",
        "module\npublic section Visible.Name\ntheorem mismatched : True := True.intro\nend Wrong\n",
        "module\npublic section 42\ntheorem unreachable : True := True.intro\n",
    ] {
        let extraction = extract_file("Malformed.lean", SourceLanguage::Lean, malformed);
        assert!(extraction.symbols.is_empty(), "{malformed}");
        assert_eq!(extraction.diagnostics.len(), 1, "{malformed}");
    }
}

#[trace("FR-051-AC-58", "FR-094-AC-20")]
#[test]
fn grammar_lemma_alias_is_not_a_direct_theorem() {
    let extraction = extract_file(
        "Lemma.lean",
        SourceLanguage::Lean,
        concat!(
            "-- formalizes: FR-001-AC-1\nlemma alias : True := True.intro\n",
            "-- formalizes: FR-001-AC-1\ntheorem actual : True := True.intro\n",
        ),
    );
    assert!(
        extraction.diagnostics.is_empty(),
        "{:?}",
        extraction.diagnostics
    );
    assert_eq!(extraction.symbols.len(), 1);
    let graph = bind(&extraction, &model(&registry()));
    assert_eq!(graph.formalizes.len(), 1);
    assert_eq!(graph.formalizes[0].symbol, "actual");
    assert_eq!(graph.formalizes_findings.len(), 1);
    assert_eq!(
        graph.formalizes_findings[0].kind,
        FormalizesFindingKind::Unbound
    );
    assert_eq!(graph.formalizes_findings[0].line, 1);
}

#[trace("FR-051-AC-58", "FR-094-AC-19")]
#[test]
fn lean_qualification_escapes_only_substantive_source_components() {
    let source = r#"namespace «B»
-- formalizes: FR-001-AC-1
theorem «ordinary» : True := True.intro
theorem «if» : True := True.intro
theorem «α₂'?!» : True := True.intro
theorem «é» : True := True.intro
theorem «λ» : True := True.intro
theorem «漢» : True := True.intro
-- formalizes: FR-001-AC-1
theorem «a.b» : True := True.intro
theorem «a space» : True := True.intro
theorem «#x.y» : True := True.intro
theorem «_root_».globalCanon : True := True.intro
end B
"#;
    let extraction = extract_file("Names.lean", SourceLanguage::Lean, source);
    assert!(
        extraction.diagnostics.is_empty(),
        "{:?}",
        extraction.diagnostics
    );
    assert_eq!(
        extraction
            .symbols
            .iter()
            .map(|symbol| symbol.qualified_name.as_str())
            .collect::<Vec<_>>(),
        [
            "B.ordinary",
            "B.if",
            "B.α₂'?!",
            "B.é",
            "B.«λ»",
            "B.«漢»",
            "B.«a.b»",
            "B.«a space»",
            "B.«#x.y»",
            "globalCanon",
        ]
    );
    let reformatted = extract_file(
        "Names.lean",
        SourceLanguage::Lean,
        &source.replace("«B»", "B").replace("«ordinary»", "ordinary"),
    );
    assert_eq!(
        extraction
            .symbols
            .iter()
            .map(|symbol| &symbol.id)
            .collect::<Vec<_>>(),
        reformatted
            .symbols
            .iter()
            .map(|symbol| &symbol.id)
            .collect::<Vec<_>>()
    );

    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "spec/FR-001.md", &requirement("FR-001"));
    let registry = registry();
    let mut graph = bind(&extraction, &model(&registry));
    resolve_formalizes(
        &mut graph,
        &Spec::from_path(&dir.path().join("spec")),
        &registry,
        dir.path(),
    );
    for (query, expected) in [
        (Query::SymbolName("ordinary".to_string()), "B.ordinary"),
        (Query::SymbolName("«a.b»".to_string()), "B.«a.b»"),
        (
            Query::Symbol {
                path: "Names.lean".into(),
                qualified_name: "B.ordinary".into(),
            },
            "B.ordinary",
        ),
        (
            Query::Symbol {
                path: "Names.lean".into(),
                qualified_name: "B.«a.b»".into(),
            },
            "B.«a.b»",
        ),
    ] {
        let hits = search(&graph, &extraction, &query).unwrap();
        assert_eq!(hits.formalizes.len(), 1);
        assert_eq!(hits.formalizes[0].symbol, expected);
    }
}

#[trace("FR-062-AC-28")]
#[test]
fn lean_forms_are_admitted_only_under_formalizes() {
    let registry = registry();
    let model = model(&registry);
    let form = &model.trace_tags.formalizes[0];
    for section in ["markers", "implements"] {
        let mut misplaced = TraceabilityModel::default();
        if section == "markers" {
            misplaced.trace_tags.markers.push(form.clone());
        } else {
            misplaced.trace_tags.implements.push(form.clone());
        }
        let errors = misplaced.validate();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].reason.contains(&form.name) && errors[0].reason.contains(section));
    }
}

#[trace("FR-094-AC-19", "FR-094-AC-20")]
#[test]
fn lean_marker_attachment_is_structural_and_query_keeps_authored_id() {
    let source = r#"-- formalizes: ix://example/lean/FR-001-AC-1

-- explanation
/-- proof docs -/
@[simp]
theorem attached : True := True.intro
theorem trailing : True := True.intro -- formalizes: FR-001-AC-1
/- outer
   /- -- formalizes: FR-001-AC-1 -/
   -- formalizes: FR-001-AC-1
-/
theorem afterBlock : True := True.intro
theorem body : True := by
  -- formalizes: FR-001-AC-1
  exact True.intro
-- formalizes: FR-001-AC-1
namespace Other
theorem afterScope : True := True.intro
-- formalizes: FR-001-AC-1
def text := "-- formalizes: FR-001-AC-1"
theorem afterDefinition : True := True.intro
-- formalizes: FR-001-AC-1
set_option pp.all true in
theorem wrapped : True := True.intro
end Other
-- formalizes: FR-001-AC-1
"#;
    let extraction = extract_file("src/Proof.lean", SourceLanguage::Lean, source);
    assert!(
        extraction.diagnostics.is_empty(),
        "{:?}",
        extraction.diagnostics
    );
    let registry = registry();
    let mut graph = bind(&extraction, &model(&registry));
    assert_eq!(graph.formalizes.len(), 1, "{:?}", graph.formalizes);
    let unbound: Vec<_> = graph
        .formalizes_findings
        .iter()
        .map(|finding| (finding.kind, finding.line))
        .collect();
    assert_eq!(
        unbound,
        [16, 19, 22, 26].map(|line| (FormalizesFindingKind::Unbound, line))
    );
    assert!(
        search(&graph, &extraction, &Query::Id("FR-001-AC-1".into()))
            .unwrap()
            .formalizes
            .is_empty()
    );
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "spec/FR-001.md", &requirement("FR-001"));
    let spec = Spec::from_members(vec![CorpusMember {
        identity: Some("example/lean".to_string()),
        load: load_repo(&dir.path().join("spec")),
    }])
    .expect("named corpus");
    resolve_formalizes(&mut graph, &spec, &registry, dir.path());
    let (claim, criterion) = graph
        .resolved_lean_formalizations()
        .next()
        .expect("resolved claim");
    assert_eq!(criterion.source, "acceptance-criterion");
    assert_eq!(criterion.document, "spec/FR-001.md");
    assert_eq!(criterion.id, "FR-001-AC-1");
    assert_eq!(claim.trace_id, "ix://example/lean/FR-001-AC-1");
    for query in [
        Query::Id("FR-001-AC-1".into()),
        Query::Id("ix://example/lean/FR-001-AC-1".into()),
        Query::Symbol {
            path: "src/Proof.lean".into(),
            qualified_name: "attached".into(),
        },
    ] {
        assert_eq!(
            search(&graph, &extraction, &query)
                .unwrap()
                .formalizes
                .as_slice(),
            std::slice::from_ref(claim)
        );
    }
    assert!(search(
        &graph,
        &extraction,
        &Query::Id("ix://wrong/repo/FR-001-AC-1".into())
    )
    .unwrap()
    .formalizes
    .is_empty());
    assert!(bind(&extraction, registry.traceability().expect("no form"))
        .formalizes
        .is_empty());

    let between_prefix_and_theorem = extract_file(
        "Prefix.lean",
        SourceLanguage::Lean,
        "@[simp]\n-- formalizes: FR-001-AC-1\ntheorem prefixed : True := True.intro\n",
    );
    let graph = bind(&between_prefix_and_theorem, &model(&registry));
    assert_eq!(graph.formalizes.len(), 1, "{:?}", graph.formalizes_findings);
    assert_eq!(graph.formalizes[0].symbol, "prefixed");
}

#[trace("FR-094-AC-21")]
#[test]
fn anonymous_inventory_rejects_qualified_markers_and_queries() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "spec/FR-001.md", &requirement("FR-001"));
    let spec = Spec::from_path(&dir.path().join("spec"));
    let registry = registry();
    let extraction = extract_file(
        "Proof.lean",
        SourceLanguage::Lean,
        concat!(
            "-- formalizes: ix://wrong/repo/FR-001-AC-1\ntheorem wrong : True := True.intro\n",
            "-- formalizes: FR-001-AC-1\ntheorem right : True := True.intro\n",
        ),
    );
    let mut graph = bind(&extraction, &model(&registry));
    resolve_formalizes(&mut graph, &spec, &registry, dir.path());
    assert_eq!(graph.formalizes_unknown.len(), 1);
    assert_eq!(
        graph.formalizes_unknown[0].trace_id,
        "ix://wrong/repo/FR-001-AC-1"
    );
    assert_eq!(
        graph
            .resolved_lean_formalizations()
            .map(|(claim, _)| claim.symbol.as_str())
            .collect::<Vec<_>>(),
        ["right"]
    );
    for (id, count) in [("ix://wrong/repo/FR-001-AC-1", 0), ("FR-001-AC-1", 1)] {
        assert_eq!(
            search(&graph, &extraction, &Query::Id(id.into()))
                .unwrap()
                .formalizes
                .len(),
            count
        );
    }
}

#[trace("FR-094-AC-21", "FR-094-AC-22")]
#[test]
fn criterion_joins_use_authority_and_document_without_moving_coverage() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "a/spec/FR-001.md", &requirement("FR-001"));
    write(dir.path(), "b/spec/FR-001.md", &requirement("FR-001"));
    let specs = || {
        Spec::from_members(
            ["a", "b"]
                .map(|repo| CorpusMember {
                    identity: Some(format!("example/{repo}")),
                    load: load_repo(&dir.path().join(repo).join("spec")),
                })
                .into(),
        )
        .expect("corpus")
    };
    let registry = registry();
    let model = model(&registry);
    let extraction = extract_file(
        "Proof.lean",
        SourceLanguage::Lean,
        concat!(
            "-- formalizes: ix://example/a/FR-001-AC-1, ix://example/a/FR-001-AC-1\n",
            "theorem a : True := True.intro\n",
            "-- formalizes: ix://example/b/FR-001-AC-1\ntheorem b : True := True.intro\n",
            "-- formalizes: FR-001-AC-1, ix://example/nope/FR-001-AC-1, FR-001, FR-404-AC-1\n",
            "theorem wrong : True := True.intro\n",
        ),
    );
    assert!(
        extraction.diagnostics.is_empty(),
        "{:?}",
        extraction.diagnostics
    );
    let mut graph = bind(&extraction, &model);
    let spec = specs();
    let unresolved_report = compute(&spec, &registry, &graph, dir.path()).expect("report");
    resolve_formalizes(&mut graph, &spec, &registry, dir.path());
    let report = compute(&spec, &registry, &graph, dir.path()).expect("resolved report");
    let control = compute(
        &spec,
        &registry,
        &bind(&Default::default(), &model),
        dir.path(),
    )
    .expect("control");
    assert_eq!(report.diagnostics, unresolved_report.diagnostics);
    assert_eq!(report.totals, control.totals);
    assert_eq!(report.untracked_symbols, control.untracked_symbols);
    assert!(
        graph.verifies.is_empty() && graph.implements.is_empty() && graph.binding_census.is_empty()
    );
    assert_eq!(graph.formalizes_unknown.len(), 4);
    assert_eq!(
        graph
            .formalizes_findings
            .iter()
            .map(|f| f.kind)
            .collect::<Vec<_>>(),
        [FormalizesFindingKind::Duplicate]
    );
    assert_eq!(
        graph
            .resolved_lean_formalizations()
            .map(|(r, c)| (r.symbol.as_str(), c.document.as_str()))
            .collect::<Vec<_>>(),
        [("a", "a/spec/FR-001.md"), ("b", "b/spec/FR-001.md")]
    );
    for (query, expected) in [
        ("FR-001-AC-1", vec![]),
        ("ix://example/a/FR-001-AC-1", vec!["a"]),
        ("ix://example/b/FR-001-AC-1", vec!["b"]),
        ("ix://example/nope/FR-001-AC-1", vec![]),
    ] {
        let hits = search(&graph, &extraction, &Query::Id(query.into())).unwrap();
        assert_eq!(
            hits.formalizes
                .iter()
                .map(|r| r.symbol.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }
    write(dir.path(), "a/spec/FR-002.md", &requirement("FR-002"));
    let mut graph = bind(&extraction, &model);
    resolve_formalizes(&mut graph, &specs(), &registry, dir.path());
    assert_eq!(
        graph
            .formalizes
            .iter()
            .map(|claim| claim.symbol.as_str())
            .collect::<Vec<_>>(),
        ["b"]
    );
}

#[trace("FR-094-AC-19", "FR-094-AC-22")]
#[test]
fn lean_and_qsl_forms_are_isolated_even_when_patterns_overlap() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        dir.path(),
        "Proof.lean",
        "-- formalizes: FR-001-AC-1\ntheorem t : True := True.intro\n",
    );
    write(
        dir.path(),
        "Rules.qsl",
        "// formalizes: FR-001\npre P1 using v on M::Server::request { }\n",
    );
    let extraction = extract_tree(dir.path());
    let registry = registry();
    let mut model = model(&registry);
    let foreign = r#"trace_tags:
  formalizes:
  - name: broad-qsl
    language: qsl
    syntax: comment
    pattern: '^..\s*formalizes:\s*(.*)$'
"#;
    let qsl: TraceabilityModel = serde_yaml::from_str(foreign).expect("QSL form");
    let control = bind(&extraction, &qsl);
    assert_eq!(control.formalizes.len(), 1);
    let mut broad_lean = model.trace_tags.formalizes.remove(0);
    broad_lean.pattern = qsl.trace_tags.formalizes[0].pattern.clone();
    model.trace_tags.formalizes = vec![broad_lean, qsl.trace_tags.formalizes[0].clone()];
    let mixed = bind(&extraction, &model);
    assert_eq!(mixed.formalizes.len(), 2);
    assert_eq!(mixed.formalizes[0].form, "lean-formalizes-comment");
    assert_eq!(mixed.formalizes[1..], control.formalizes);
    assert_eq!(mixed.binding_census, control.binding_census);
}
