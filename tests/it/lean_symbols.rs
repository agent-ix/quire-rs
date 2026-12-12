use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::corpus::{walk::load_repo, CorpusMember, Spec};
use quire_rs::coverage::{compute, resolve_formalizes};
use quire_rs::symbols::lean_bindings::{LeanBindingError, LeanManifest, LeanNameComponent};
use quire_rs::symbols::trace::bind;
use quire_rs::symbols::trace_search::{search, Query};
use quire_rs::symbols::{extract_tree, extract_tree_scoped};
use quire_rs::traceability::TraceabilityModel;
use quire_rs::Registry;
use serde_json::{json, Value};

const REVISION: &str = "1111111111111111111111111111111111111111";
const PROOF: &str = "src/Proof.lean";

fn registry() -> Registry {
    let module = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/traceability/obligations-catalog");
    Registry::load_module(&module).expect("fixture module")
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

fn compiler_binding(name: &[&str], criterion_id: &str) -> Value {
    let theorem: Vec<_> = name
        .iter()
        .map(|part| json!({"kind":"string","value":part}))
        .collect();
    json!({"theorem":theorem, "criterion_id":criterion_id})
}

fn compiler_export(bindings: &[Value]) -> Value {
    json!({
        "schema":"ix-trace-lean.bindings/v1",
        "revision":REVISION,
        "toolchain":{"version":"4.36.0", "commit":"611c117bfaf7b7ae1cfcf246ce6fba31e8f509e9"},
        "modules":[{"module":"Proof", "path":PROOF, "bindings":bindings}]
    })
}

fn parse(artifact: &Value, revision: &str) -> Result<LeanManifest, LeanBindingError> {
    LeanManifest::parse(&serde_json::to_vec(artifact).expect("JSON"), revision)
}

#[trace("FR-051-AC-58", "FR-051-AC-59", "FR-094-AC-22")]
#[test]
fn scoped_inventory_keeps_lean_paths_without_parsing_comments_or_blocking_qsl() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        dir.path(),
        PROOF,
        "-- formalizes: FR-001-AC-1\ntheorem t : True := True.intro\n",
    );
    write(dir.path(), "Excluded.lean", "Lean syntax is not read.");
    write(dir.path(), ".hidden.lean", "Lean syntax is not read.");
    write(
        dir.path(),
        "Rules.qsl",
        "// formalizes: FR-001\npre P1 using v on M::Server::request { }\n",
    );
    let extraction = extract_tree_scoped(dir.path(), &[], &["Excluded.lean".to_string()]);
    assert_eq!(
        extraction
            .lean_source_paths
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [PROOF]
    );
    assert!(extraction.source_of(PROOF).is_none());
    assert!(extraction.require_available().is_ok());
    let model: TraceabilityModel = serde_yaml::from_str(
        r#"
trace_tags:
  formalizes:
  - name: qsl-comment
    language: qsl
    syntax: comment
    pattern: '^//\s*formalizes:\s*(.*)$'
"#,
    )
    .expect("QSL form");
    let graph = bind(&extraction, &model);
    assert!(!graph.lean_bindings_imported);
    let before = search(&graph, &extraction, &Query::Id("FR-001".into())).expect("QSL query");
    assert_eq!(before.formalizes.len(), 1);
    assert_eq!(before.formalizes[0].symbol, "P1");

    let mut graph = graph;
    let manifest = parse(
        &compiler_export(&[compiler_binding(&["t"], "FR-001-AC-1")]),
        REVISION,
    )
    .expect("export");
    manifest.import(&extraction, &mut graph).expect("import");
    let after = search(&graph, &extraction, &Query::Id("FR-001".into())).expect("QSL query");
    assert_eq!(before, after);
}

#[trace("FR-062-AC-28")]
#[test]
fn legacy_lean_comment_forms_are_refused() {
    let form = quire_rs::traceability::TraceMarkerForm {
        name: "legacy-lean".into(),
        language: quire_rs::traceability::SourceLanguage::Lean,
        pattern: "(.*)".into(),
        template: None,
        syntax: Some(quire_rs::traceability::TraceMarkerSyntax::Comment),
        entry_paths: None,
    };
    for section in ["markers", "implements", "formalizes"] {
        let mut model = TraceabilityModel::default();
        match section {
            "markers" => model.trace_tags.markers.push(form.clone()),
            "implements" => model.trace_tags.implements.push(form.clone()),
            "formalizes" => model.trace_tags.formalizes.push(form.clone()),
            _ => unreachable!(),
        }
        let errors = model.validate();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].reason.contains(section) && errors[0].reason.contains(&form.name),
            "{errors:?}"
        );
    }
}

#[trace("FR-094-AC-19", "FR-094-AC-21")]
#[test]
fn elaborated_names_keep_structure_and_authored_ids_across_queries() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "spec/FR-001.md", &requirement("FR-001"));
    write(dir.path(), PROOF, "Opaque to the importer");
    let spec = Spec::from_members(vec![CorpusMember {
        identity: Some("example/lean".into()),
        load: load_repo(&dir.path().join("spec")),
    }])
    .expect("named corpus");
    let extraction = extract_tree_scoped(dir.path(), &[Path::new("spec")], &[]);
    let registry = registry();
    let mut graph = bind(&extraction, registry.traceability().expect("model"));
    let manifest = parse(
        &compiler_export(&[
            compiler_binding(&["Namespace", "a.b"], "ix://example/lean/FR-001-AC-1"),
            json!({
                "theorem":[{"kind":"string","value":"Namespace"},{"kind":"number","value":"123"}],
                "criterion_id":"FR-001-AC-1",
                "line":9
            }),
            compiler_binding(&["Namespace", "123"], "FR-001-AC-1"),
        ]),
        REVISION,
    )
    .expect("export");
    manifest.import(&extraction, &mut graph).expect("import");
    assert!(
        search(&graph, &extraction, &Query::Id("FR-001-AC-1".into()))
            .expect("unresolved query")
            .formalizes
            .is_empty()
    );
    resolve_formalizes(&mut graph, &spec, &registry, dir.path());
    let mut forward = Vec::new();
    for query in [
        Query::Id("FR-001-AC-1".into()),
        Query::Id("ix://example/lean/FR-001-AC-1".into()),
    ] {
        let result = search(&graph, &extraction, &query).expect("query");
        assert_eq!(result.formalizes.len(), 3);
        if forward.is_empty() {
            forward = result.formalizes;
        } else {
            assert_eq!(result.formalizes, forward);
        }
    }
    for query in [
        Query::Symbol {
            path: PROOF.into(),
            qualified_name: "Namespace.«a.b»".into(),
        },
        Query::SymbolName("«a.b»".into()),
    ] {
        let result = search(&graph, &extraction, &query).expect("query");
        assert_eq!(result.formalizes.len(), 1);
        let claim = &result.formalizes[0];
        assert_eq!(claim.trace_id, "ix://example/lean/FR-001-AC-1");
        assert_eq!(claim.line, None);
        assert!(claim.is_lean());
        assert_eq!(
            graph.lean_declarations[&claim.symbol_id].theorem,
            [
                LeanNameComponent::String("Namespace".into()),
                LeanNameComponent::String("a.b".into())
            ]
        );
    }
    let located = forward
        .iter()
        .find(|claim| claim.line == Some(9))
        .expect("line");
    assert_eq!(located.symbol, "Namespace.123");
    assert!(forward
        .iter()
        .any(|claim| claim.symbol == "Namespace.«123»"));
    assert!(search(
        &graph,
        &extraction,
        &Query::Id("ix://wrong/repo/FR-001-AC-1".into())
    )
    .expect("query")
    .formalizes
    .is_empty());
}

#[trace("FR-094-AC-20")]
#[test]
fn native_compiler_export_roundtrips_with_its_declaration_line() {
    let bytes = include_bytes!("../fixtures/traceability/lean-bindings-v1.json");
    let artifact: Value = serde_json::from_slice(bytes).expect("compiler-exported JSON");
    let revision = artifact["revision"].as_str().expect("fixture revision");
    let manifest = LeanManifest::parse(bytes, revision).expect("export");
    assert_eq!(
        serde_json::to_value(&manifest).expect("serialized export"),
        artifact
    );

    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "Proof.lean", "Opaque to the importer");
    let extraction = extract_tree(dir.path());
    let mut graph = bind(&extraction, &TraceabilityModel::default());
    manifest
        .import(&extraction, &mut graph)
        .expect("scoped import");
    assert_eq!(graph.formalizes.len(), 1);
    assert_eq!(graph.formalizes[0].symbol, "Demo.reverse_empty");
    assert_eq!(graph.formalizes[0].line, Some(6));
    assert!(quire_rs::symbols::lean_bindings::is_lean_module_name(
        "Proof.α₂"
    ));
    assert!(!quire_rs::symbols::lean_bindings::is_lean_module_name(
        "--flag"
    ));
}

#[cfg(unix)]
#[trace("FR-094-AC-19", "FR-094-AC-20")]
#[test]
fn scoped_import_accepts_a_colon_in_a_posix_path() {
    let path = "src:lean/Proof.lean";
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), path, "Opaque to the importer");
    let extraction = extract_tree(dir.path());

    let mut artifact = compiler_export(&[compiler_binding(&["Proof", "t"], "FR-001-AC-1")]);
    artifact["modules"][0]["path"] = json!(path);
    let manifest = parse(&artifact, REVISION).expect("export");
    let mut graph = bind(&extraction, &TraceabilityModel::default());
    manifest
        .import(&extraction, &mut graph)
        .expect("scoped import");
    assert_eq!(graph.formalizes.len(), 1);
    assert_eq!(graph.formalizes[0].path, path);
}

#[trace("FR-094-AC-20")]
#[test]
fn invalid_or_out_of_scope_exports_leave_graph_untouched() {
    let good = compiler_export(&[compiler_binding(&["Proof", "t"], "FR-001-AC-1")]);
    assert!(matches!(
        parse(&good, "another"),
        Err(LeanBindingError::Stale { .. })
    ));

    let mut malformed = good.clone();
    malformed["modules"][0]["bindings"][0]["theorem"][0] = json!({"kind":"number","value":"01"});
    assert!(matches!(
        parse(&malformed, REVISION),
        Err(LeanBindingError::Binding { .. })
    ));
    malformed = good.clone();
    malformed["modules"][0]["bindings"][0]["line"] = json!(0);
    assert!(matches!(
        parse(&malformed, REVISION),
        Err(LeanBindingError::Json(_))
    ));
    malformed = good.clone();
    malformed["toolchain"]["commit"] = json!("wrong");
    assert!(matches!(
        parse(&malformed, REVISION),
        Err(LeanBindingError::Toolchain { .. })
    ));
    malformed = good.clone();
    for path in ["../outside.lean", "C:/outside.lean", "z:relative.lean"] {
        malformed["modules"][0]["path"] = json!(path);
        assert!(matches!(
            parse(&malformed, REVISION),
            Err(LeanBindingError::Path(_))
        ));
    }
    malformed = good.clone();
    let modules = malformed["modules"].as_array_mut().expect("modules");
    modules.push(modules[0].clone());
    assert!(matches!(
        parse(&malformed, REVISION),
        Err(LeanBindingError::DuplicateModule { .. })
    ));
    malformed = good.clone();
    let bindings = malformed["modules"][0]["bindings"]
        .as_array_mut()
        .expect("bindings");
    bindings.push(bindings[0].clone());
    assert!(matches!(
        parse(&malformed, REVISION),
        Err(LeanBindingError::DuplicateBinding { .. })
    ));

    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), PROOF, "Opaque");
    let extraction = extract_tree(dir.path());
    let mut artifact = good;
    artifact["modules"]
        .as_array_mut()
        .expect("modules")
        .push(json!({"module":"Additional", "path":"Missing.lean", "bindings":[]}));
    let manifest = parse(&artifact, REVISION).expect("well-shaped export");
    let mut graph = bind(&extraction, &TraceabilityModel::default());
    let original = graph.clone();
    assert!(matches!(
        manifest.import(&extraction, &mut graph),
        Err(LeanBindingError::OutsideScope { .. })
    ));
    assert_eq!(graph, original);
}

#[trace("FR-094-AC-21", "FR-094-AC-22")]
#[test]
fn scoped_criterion_collisions_and_missing_ids_do_not_change_coverage() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), PROOF, "Opaque");
    write(dir.path(), "a/spec/FR-001.md", &requirement("FR-001"));
    write(dir.path(), "b/spec/FR-001.md", &requirement("FR-001"));
    let spec = Spec::from_members(
        ["a", "b"]
            .map(|repo| CorpusMember {
                identity: Some(format!("example/{repo}")),
                load: load_repo(&dir.path().join(repo).join("spec")),
            })
            .into(),
    )
    .expect("corpus");
    let registry = registry();
    let extraction = extract_tree(dir.path());
    let control = bind(&extraction, registry.traceability().expect("model"));
    let mut graph = control.clone();
    parse(
        &compiler_export(&[
            compiler_binding(&["a"], "ix://example/a/FR-001-AC-1"),
            compiler_binding(&["b"], "ix://example/b/FR-001-AC-1"),
            compiler_binding(&["ambiguous"], "FR-001-AC-1"),
            compiler_binding(&["wrongAuthority"], "ix://example/nope/FR-001-AC-1"),
            compiler_binding(&["unknown"], "F1_Case_19"),
            compiler_binding(&["normalized"], "ix://example/a/FR_001_AC_1"),
            compiler_binding(&["notACriterion"], "FR-001"),
        ]),
        REVISION,
    )
    .expect("export")
    .import(&extraction, &mut graph)
    .expect("import");
    let unresolved = compute(&spec, &registry, &graph, dir.path()).expect("unresolved report");
    resolve_formalizes(&mut graph, &spec, &registry, dir.path());
    let report = compute(&spec, &registry, &graph, dir.path()).expect("resolved report");
    let control = compute(&spec, &registry, &control, dir.path()).expect("control");
    assert_eq!(report.diagnostics, unresolved.diagnostics);
    assert_eq!(report.totals, control.totals);
    assert_eq!(report.untracked_symbols, control.untracked_symbols);
    assert!(
        graph.verifies.is_empty() && graph.implements.is_empty() && graph.binding_census.is_empty()
    );
    assert_eq!(graph.formalizes_unknown.len(), 4);
    assert_eq!(
        graph
            .resolved_lean_formalizations()
            .map(|(r, c)| (r.symbol.as_str(), c.document.as_str()))
            .collect::<Vec<_>>(),
        [
            ("a", "a/spec/FR-001.md"),
            ("b", "b/spec/FR-001.md"),
            ("normalized", "a/spec/FR-001.md")
        ]
    );
    assert!(
        search(&graph, &extraction, &Query::Id("FR-001-AC-1".into()))
            .expect("query")
            .formalizes
            .is_empty()
    );
}
