//! FR-058-AC-12..22 — the `where` field-value selector on a required relation
//! (TC-2248..TC-2257).
//!
//! The field name, the values, the kinds and the verbs all come from manifests
//! written here; nothing in the engine knows any of them (FR-058-CON-3).

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::corpus::{relation_report, RelationReportMember, Spec};
use quire_rs::grammar::{GrammarSeverityLevel, GrammarSeverityMap};
use quire_rs::symbols::extract_tree;
use quire_rs::symbols::trace::SymbolGraph;
use quire_rs::{
    build_assurance_export, validate_bundle_at, AssuranceInput, BundleFinding, BundlePosture,
    BundleReport, Registry,
};

fn fixture_module() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/traceability/required-relations-where")
}

fn tmpdir(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("quire_reqrel_where_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("mkdir");
    p
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir");
    }
    fs::write(path, body).expect("write");
}

/// An NFR whose frontmatter carries `field_line` verbatim (or nothing) and an
/// optional outgoing edge.
fn nfr(id: &str, field_line: &str, edge: Option<(&str, &str)>) -> String {
    let relationships = edge
        .map(|(verb, target)| {
            format!("relationships:\n  - target: \"{target}\"\n    type: \"{verb}\"\n")
        })
        .unwrap_or_default();
    format!(
        "---\nid: {id}\ntype: NFR\ntitle: A quality\n{field_line}\n{relationships}---\n\n## Description\n\nThe system shall be so.\n"
    )
}

fn attr(value: &str) -> String {
    format!("quality_attribute: {value}")
}

fn threat(id: &str, edge: Option<(&str, &str)>) -> String {
    let relationships = edge
        .map(|(verb, target)| {
            format!("relationships:\n  - target: \"{target}\"\n    type: \"{verb}\"\n")
        })
        .unwrap_or_default();
    format!("---\nid: {id}\ntype: Threat\ntitle: A threat\n{relationships}---\n\n## Description\n\nA threat.\n")
}

fn registry() -> Registry {
    Registry::load_module(&fixture_module()).expect("load")
}

/// A module whose only relation is `relation_yaml`, over the fixture's schema.
fn module_with(tag: &str, relation_yaml: &str) -> PathBuf {
    let dir = tmpdir(&format!("mod_{tag}"));
    write(
        &dir,
        "schemas/nfr.schema.json",
        &fs::read_to_string(fixture_module().join("schemas/nfr.schema.json")).expect("schema"),
    );
    write(
        &dir,
        "schemas/threat.schema.json",
        &fs::read_to_string(fixture_module().join("schemas/threat.schema.json")).expect("schema"),
    );
    write(
        &dir,
        "manifest.yaml",
        &format!(
            "name: where-{tag}\nversion: 0.1.0\ndescription: d\narchetypes:\n- kind: NFR\n  name: NFR\n  frontmatter_schema_ref: schemas/nfr.schema.json\n- kind: Threat\n  name: Threat\n  frontmatter_schema_ref: schemas/threat.schema.json\ntraceability:\n  required_relations:\n  - name: sel\n    from: NFR\n    edges: [mitigates]\n    to: [Threat]\n    direction: outgoing\n    check: sel-check\n{relation_yaml}"
        ),
    );
    dir
}

fn findings<'r>(report: &'r BundleReport, reason: &str) -> Vec<&'r BundleFinding> {
    report
        .errors
        .iter()
        .chain(report.warnings.iter())
        .filter(|f| f.reason == reason)
        .collect()
}

fn run(root: &Path, registry: &Registry) -> BundleReport {
    validate_bundle_at(root, registry, BundlePosture::Okf)
}

/// Ids named by the findings of one check, sorted.
fn ids(report: &BundleReport, reason: &str) -> Vec<String> {
    let mut v: Vec<String> = findings(report, reason)
        .iter()
        .map(|f| f.message.split('\'').nth(1).unwrap_or("").to_string())
        .collect();
    v.sort();
    v
}

#[trace("FR-058-AC-12", "FR-058-AC-15")]
#[test]
fn tc2248_where_selects_by_field_value_and_narrows_only_the_obliged_side() {
    let root = tmpdir("2248");
    // Outgoing: selected+no edge (reported), selected+edge (clean),
    // outside values with and without edge (never reported).
    write(&root, "T-001.md", &threat("T-001", None));
    write(&root, "N-001.md", &nfr("N-001", &attr("security"), None));
    write(
        &root,
        "N-002.md",
        &nfr("N-002", &attr("safety"), Some(("mitigates", "T-001"))),
    );
    write(&root, "N-003.md", &nfr("N-003", &attr("usability"), None));
    write(
        &root,
        "N-004.md",
        &nfr("N-004", &attr("usability"), Some(("mitigates", "T-001"))),
    );
    // Incoming relation (security only): a Threat whose own NFR-side field is
    // irrelevant still satisfies it; the source here is a Threat, so `where`
    // never filters it. N-005 is targeted by T-002, N-001 by nothing.
    write(
        &root,
        "N-005.md",
        &nfr("N-005", &attr("security"), Some(("mitigates", "T-001"))),
    );
    write(
        &root,
        "T-002.md",
        &threat("T-002", Some(("mitigated_by", "N-005"))),
    );

    let report = run(&root, &registry());
    assert_eq!(
        ids(&report, "unjustified-classified-nfr"),
        vec!["N-001"],
        "{report:?}"
    );
    assert_eq!(
        ids(&report, "untargeted-security-nfr"),
        vec!["N-001"],
        "N-005 is targeted by T-002, N-001 by nothing: {report:?}"
    );
    fs::remove_dir_all(&root).ok();

    // `to` stays constrained exactly as without `where`: an edge to a document
    // of another kind, or to nothing in the bundle, does not satisfy; and an
    // incoming edge from a non-`to` kind does not satisfy the incoming relation.
    let root = tmpdir("2248b");
    write(&root, "N-010.md", &nfr("N-010", &attr("usability"), None));
    write(
        &root,
        "N-011.md",
        &nfr("N-011", &attr("security"), Some(("mitigates", "N-010"))),
    );
    write(
        &root,
        "N-012.md",
        &nfr("N-012", &attr("safety"), Some(("mitigates", "T-404"))),
    );
    write(
        &root,
        "N-013.md",
        &nfr("N-013", &attr("usability"), Some(("mitigated_by", "N-011"))),
    );
    let report = run(&root, &registry());
    assert_eq!(
        ids(&report, "unjustified-classified-nfr"),
        vec!["N-011", "N-012"],
        "{report:?}"
    );
    assert_eq!(
        ids(&report, "untargeted-security-nfr"),
        vec!["N-011"],
        "an NFR-sourced edge is not a Threat: {report:?}"
    );
    fs::remove_dir_all(&root).ok();
}

#[trace("FR-058-AC-13")]
#[test]
fn tc2249_absent_null_empty_or_non_string_values_are_not_selected() {
    let root = tmpdir("2249");
    let cases = [
        ("N-001", String::new()),
        ("N-002", "quality_attribute: null".to_string()),
        ("N-003", "quality_attribute: \"\"".to_string()),
        ("N-004", "quality_attribute: 7".to_string()),
        ("N-005", "quality_attribute: [security]".to_string()),
        ("N-006", "quality_attribute: {a: security}".to_string()),
    ];
    for (id, line) in &cases {
        write(&root, &format!("{id}.md"), &nfr(id, line, None));
    }
    for posture in [BundlePosture::Okf, BundlePosture::Strict] {
        let report = validate_bundle_at(&root, &registry(), posture);
        for reason in [
            "unjustified-classified-nfr",
            "untargeted-security-nfr",
            "reliability-nfr-orphan",
            "undeclared-relation-vocabulary",
        ] {
            assert!(
                findings(&report, reason).is_empty(),
                "{reason} must not fire: {:?}",
                findings(&report, reason)
            );
        }
    }
    fs::remove_dir_all(&root).ok();
}

#[trace("FR-058-AC-14")]
#[test]
fn tc2250_matching_trims_and_folds_ascii_case_on_both_sides() {
    let root = tmpdir("2250");
    write(
        &root,
        "N-001.md",
        &nfr("N-001", "quality_attribute: \" Security \"", None),
    );
    write(&root, "N-002.md", &nfr("N-002", &attr("SAFETY"), None));
    write(&root, "N-003.md", &nfr("N-003", &attr("secur1ty"), None));
    write(&root, "N-004.md", &nfr("N-004", &attr("security-x"), None));

    let report = run(&root, &registry());
    assert_eq!(
        ids(&report, "unjustified-classified-nfr"),
        vec!["N-001", "N-002"]
    );

    // Entries fold too: `values: [" Security "]` selects `security`.
    let dir = module_with(
        "2250",
        "    where: { field: quality_attribute, values: [\" SECURITY \"] }\n",
    );
    let reg = Registry::load_module(&dir).expect("load");
    write(&root, "N-005.md", &nfr("N-005", &attr("security"), None));
    let report = run(&root, &reg);
    assert!(ids(&report, "sel-check").contains(&"N-005".to_string()));
    assert!(!ids(&report, "sel-check").contains(&"N-002".to_string()));
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

#[trace("FR-058-AC-16")]
#[test]
fn tc2251_exclude_exempts_a_selected_document() {
    let root = tmpdir("2251");
    write(
        &root,
        "legacy/N-001.md",
        &nfr("N-001", &attr("reliability"), None),
    );
    write(&root, "N-002.md", &nfr("N-002", &attr("reliability"), None));
    let report = run(&root, &registry());
    assert_eq!(ids(&report, "reliability-nfr-orphan"), vec!["N-002"]);
    fs::remove_dir_all(&root).ok();
}

#[trace("FR-058-AC-17")]
#[test]
fn tc2252_dead_from_kind_reports_with_and_without_where() {
    let root = tmpdir("2252");
    write(&root, "N-001.md", &nfr("N-001", &attr("security"), None));
    let mut messages = Vec::new();
    for (tag, where_yaml) in [
        ("2252a", ""),
        (
            "2252b",
            "    where: { field: quality_attribute, values: [security] }\n",
        ),
    ] {
        let dir = module_with(tag, where_yaml);
        let manifest = fs::read_to_string(dir.join("manifest.yaml")).expect("read");
        write(
            &dir,
            "manifest.yaml",
            &manifest.replace("from: NFR", "from: NFRR"),
        );
        let report = run(&root, &Registry::load_module(&dir).expect("load"));
        let dead: Vec<_> = findings(&report, "undeclared-relation-vocabulary")
            .into_iter()
            .filter(|f| f.message.contains("from 'NFRR'"))
            .map(|f| f.message.clone())
            .collect();
        assert_eq!(dead.len(), 1, "{tag}: {report:?}");
        messages.push(dead[0].clone());
        fs::remove_dir_all(&dir).ok();
    }
    assert_eq!(messages[0], messages[1], "text is unchanged by `where`");
    fs::remove_dir_all(&root).ok();
}

#[trace("FR-058-AC-18")]
#[test]
fn tc2253_where_findings_are_advisory_and_tunable_by_their_own_key() {
    let root = tmpdir("2253");
    write(&root, "N-001.md", &nfr("N-001", &attr("safety"), None));
    for posture in [BundlePosture::Okf, BundlePosture::Strict] {
        let report = validate_bundle_at(&root, &registry(), posture);
        assert_eq!(findings(&report, "unjustified-classified-nfr").len(), 1);
        assert!(report.is_valid(), "advisory: {:?}", report.errors);
    }
    let with = |level| {
        let mut map = GrammarSeverityMap::new();
        map.insert("trace:unjustified-classified-nfr".into(), level);
        run(&root, &registry().with_grammar_severity(map))
    };
    let off = with(GrammarSeverityLevel::Off);
    assert!(findings(&off, "unjustified-classified-nfr").is_empty());
    let promoted = with(GrammarSeverityLevel::Error);
    assert!(!promoted.is_valid());
    assert_eq!(
        promoted
            .errors
            .iter()
            .filter(|f| f.reason == "unjustified-classified-nfr")
            .count(),
        1
    );
    fs::remove_dir_all(&root).ok();
}

#[trace("FR-058-AC-19")]
#[test]
fn tc2254_a_malformed_where_drops_the_relation_naming_relation_and_where() {
    let bad = [
        "    where: security\n",
        "    where: null\n",
        "    where: { values: [security] }\n",
        "    where: { field: \"  \", values: [security] }\n",
        "    where: { field: 3, values: [security] }\n",
        "    where: { field: quality_attribute }\n",
        "    where: { field: quality_attribute, values: [] }\n",
        "    where: { field: quality_attribute, values: security }\n",
        "    where: { field: quality_attribute, values: [security, \" \"] }\n",
        "    where: { field: quality_attribute, values: [security, 4] }\n",
        "    where: { field: quality_attribute, values: [security, \" SECURITY\"] }\n",
        "    where: { field: quality_attribute, values: [security], extra: 1 }\n",
    ];
    for (n, yaml) in bad.iter().enumerate() {
        let dir = module_with(&format!("2254_{n}"), yaml);
        let registry = Registry::load_module(&dir)
            .unwrap_or_else(|e| panic!("{yaml:?} must drop the relation, not the module: {e}"));
        let (kind, item, err) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!((kind, item.as_str()), ("required_relation", "sel"));
        assert!(
            err.contains("'sel'") && err.contains("`where`"),
            "{yaml:?} -> {err}"
        );
        fs::remove_dir_all(&dir).ok();
    }
}

#[trace("FR-058-AC-20")]
#[test]
fn tc2255_the_finding_names_the_selection_and_unselected_text_is_unchanged() {
    let root = tmpdir("2255");
    write(
        &root,
        "N-001.md",
        &nfr("N-001", "quality_attribute: \" Security \"", None),
    );
    let report = run(&root, &registry());
    let hit = findings(&report, "unjustified-classified-nfr");
    assert_eq!(hit.len(), 1);
    let m = &hit[0].message;
    for part in [
        "N-001",
        "classified-nfr-needs-threat",
        "quality_attribute",
        "' Security '",
    ] {
        assert!(m.contains(part), "{part} missing from {m}");
    }

    // Without `where` the text is the pre-change sentence exactly.
    let dir = module_with("2255", "");
    let report = run(&root, &Registry::load_module(&dir).expect("load"));
    let hit = findings(&report, "sel-check");
    assert_eq!(hit.len(), 1);
    assert_eq!(
        hit[0].message,
        "'N-001' has no 'mitigates' edge to any Threat — declared by 'sel'"
    );
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

#[trace("FR-058-AC-21")]
#[test]
fn tc2256_no_where_selects_everything_and_runs_are_deterministic() {
    let root = tmpdir("2256");
    write(&root, "N-002.md", &nfr("N-002", &attr("usability"), None));
    write(&root, "N-001.md", &nfr("N-001", "", None));
    let dir = module_with("2256", "");
    let reg = Registry::load_module(&dir).expect("load");
    assert_eq!(ids(&run(&root, &reg), "sel-check"), vec!["N-001", "N-002"]);

    write(&root, "N-003.md", &nfr("N-003", &attr("security"), None));
    write(&root, "N-004.md", &nfr("N-004", &attr("safety"), None));
    let first = format!("{:?}", run(&root, &registry()));
    for _ in 0..3 {
        assert_eq!(first, format!("{:?}", run(&root, &registry())));
    }
    let hits = findings(&run(&root, &registry()), "unjustified-classified-nfr")
        .iter()
        .map(|f| f.path.clone())
        .collect::<Vec<_>>();
    let mut sorted = hits.clone();
    sorted.sort();
    assert_eq!(hits, sorted, "document order");
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

#[trace("FR-058-AC-22")]
#[test]
fn tc2257_a_where_that_selects_nothing_reports_itself() {
    let root = tmpdir("2257");
    write(&root, "N-001.md", &nfr("N-001", &attr("security"), None));
    write(&root, "N-002.md", &nfr("N-002", "owner: bob", None));
    let dead = |report: &BundleReport| -> Vec<String> {
        findings(report, "undeclared-relation-vocabulary")
            .iter()
            .map(|f| f.message.clone())
            .collect()
    };
    let load = |tag: &str, yaml: &str| {
        let dir = module_with(tag, yaml);
        let reg = Registry::load_module(&dir).expect("load");
        fs::remove_dir_all(&dir).ok();
        reg
    };

    // Live field and entries: nothing, even differently cased or padded.
    let live = load(
        "2257a",
        "    where: { field: quality_attribute, values: [Security, \" safety \"] }\n",
    );
    assert!(
        dead(&run(&root, &live)).is_empty(),
        "{:?}",
        dead(&run(&root, &live))
    );

    // Misspelt field: neither in the schema nor carried by a document.
    let bad_field = load(
        "2257b",
        "    where: { field: quality_atribute, values: [security] }\n",
    );
    let msgs = dead(&run(&root, &bad_field));
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("'sel'") && msgs[0].contains("quality_atribute"));

    // Field carried by a document but absent from the schema is live; its
    // values are unchecked because no enum exists.
    let carried = load("2257c", "    where: { field: owner, values: [anyone] }\n");
    assert!(dead(&run(&root, &carried)).is_empty());

    // Entry outside the enum and held by no document.
    let bad_value = load(
        "2257d",
        "    where: { field: quality_attribute, values: [security, secrity] }\n",
    );
    let msgs = dead(&run(&root, &bad_value));
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("'sel'") && msgs[0].contains("secrity"));

    // Advisory under both postures.
    for posture in [BundlePosture::Okf, BundlePosture::Strict] {
        let r = validate_bundle_at(&root, &bad_field, posture);
        assert!(r.is_valid(), "{:?}", r.errors);
    }
    // Outside the enum but held by a document: live by the second route.
    write(
        &root,
        "N-003.md",
        &nfr("N-003", "quality_attribute: \" Secrity \"", None),
    );
    assert!(dead(&run(&root, &bad_value)).is_empty());

    // "Held" compares folded too: a padded, upper-case entry is live through a
    // document holding the lower-case value.
    let folded_held = load(
        "2257e",
        "    where: { field: quality_attribute, values: [security, SECRITY] }\n",
    );
    assert!(dead(&run(&root, &folded_held)).is_empty());

    fs::remove_dir_all(&root).ok();
}

/// An `unless` over `quality_attribute`, whose schema has an `enum`.
const UNLESS: &str = "    unless: {field: quality_attribute, values: [usability]}\n";

#[trace("FR-058-AC-57", "FR-058-AC-61")]
#[test]
fn unless_exempts_only_a_document_that_holds_the_value() {
    let root = tmpdir("unless");
    write(&root, "T-001.md", &threat("T-001", None));
    let edge = Some(("mitigates", "T-001"));
    for (id, field, edge) in [
        ("N-001", attr("usability"), None),
        ("N-002", attr("\" Usability \""), None),
        ("N-003", attr("usability"), edge),
        ("N-004", attr("security"), None),
        ("N-005", attr("security"), edge),
        ("N-006", String::new(), None),
        ("N-007", attr("~"), None),
        ("N-008", attr("\"\""), None),
        ("N-009", attr("[usability]"), None),
        ("N-010", attr("7"), None),
        ("N-011", String::new(), edge),
        ("N-012", attr("usabilty"), None),
    ] {
        write(&root, &format!("{id}.md"), &nfr(id, &field, edge));
    }
    let registry = Registry::load_module(&module_with("unless", UNLESS)).expect("load");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    let report = run(&root, &registry);
    assert_eq!(
        ids(&report, "sel-check"),
        ["N-004", "N-006", "N-007", "N-008", "N-009", "N-010", "N-012"]
    );
    let text = |id: &str| {
        let found = findings(&report, "sel-check");
        let one = found.iter().find(|f| f.message.contains(id));
        one.expect("a finding").message.clone()
    };
    for (id, held) in [
        ("N-004", "'security'"),
        ("N-006", "absent"),
        ("N-012", "'usabilty'"),
    ] {
        let named =
            format!("not exempt: `quality_attribute` is {held}, not 'usability' (`unless`)");
        assert!(text(id).ends_with(&named), "{}", text(id));
    }

    let plain = Registry::load_module(&module_with("unless_none", "")).expect("load");
    let report = run(&root, &plain);
    assert_eq!(ids(&report, "sel-check").len(), 9);
    assert!(findings(&report, "sel-check")
        .iter()
        .all(|f| f.message.ends_with("declared by 'sel'")));
}

#[trace("FR-058-AC-58")]
#[test]
fn unless_composes_with_the_other_selectors_and_the_report() {
    let root = tmpdir("unless_all");
    write(
        &root,
        "T-001.md",
        &threat("T-001", Some(("needs", "N-001"))),
    );
    write(
        &root,
        "T-002.md",
        &threat("T-002", Some(("needs", "N-002"))),
    );
    write(
        &root,
        "T-004.md",
        &threat("T-004", Some(("needs", "N-004"))),
    );
    for (id, stage) in [
        ("N-001", "stage: planned"),
        ("N-002", "stage: live"),
        ("N-003", "stage: live"),
        ("N-004", ""),
    ] {
        let field = format!("{}\n{stage}", attr("security"));
        write(&root, &format!("{id}.md"), &nfr(id, &field, None));
    }
    let other = format!("{}\nstage: live", attr("usability"));
    write(&root, "N-005.md", &nfr("N-005", &other, None));
    let all = "    where: {field: quality_attribute, values: [security]}\n    \
               unless: {field: stage, values: [planned]}\n    \
               when_any: [{verb: needs, direction: incoming, other: [Threat]}]\n    \
               exclude: ['N-004.md']\n";
    let registry = Registry::load_module(&module_with("unless_all", all)).expect("load");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    assert_eq!(ids(&run(&root, &registry), "sel-check"), ["N-002"]);

    let only = "    unless: {field: stage, values: [planned]}\n";
    let registry = Registry::load_module(&module_with("unless_rows", only)).expect("load");
    let spec = Spec::from_path(&root);
    let member = RelationReportMember {
        root: &root,
        matrix: &[],
        unread_sources: &[],
    };
    let report = relation_report(&spec, &registry, &[member], &[]).expect("report");
    let rows: Vec<&str> = report.relations[0]
        .rows
        .iter()
        .map(|row| row.document.id.as_str())
        .collect();
    let obliged = ["N-002", "N-003", "N-004", "N-005"];
    assert_eq!(rows, obliged);

    let export = build_assurance_export(AssuranceInput {
        spec: &spec,
        registry: &registry,
        corpus_root: root.as_path(),
        symbols: &extract_tree(&root),
        symbol_graph: &SymbolGraph::default(),
    })
    .expect("export");
    let subjects: Vec<&str> = export
        .relation_observations
        .iter()
        .filter_map(|o| o.subject.as_deref())
        .collect();
    assert_eq!(subjects, obliged);
}

#[trace("FR-058-AC-59")]
#[test]
fn an_unless_that_exempts_nothing_reports_itself() {
    let root = tmpdir("unless_dead");
    write(&root, "T-001.md", &threat("T-001", None));
    write(&root, "N-001.md", &nfr("N-001", &attr("security"), None));
    let dead = |tag: &str, unless: &str| -> Vec<String> {
        let registry = Registry::load_module(&module_with(tag, unless)).expect("load");
        findings(&run(&root, &registry), "undeclared-relation-vocabulary")
            .iter()
            .map(|f| f.message.clone())
            .collect()
    };
    assert_eq!(dead("unless_live", UNLESS), [""; 0]);
    let field = dead(
        "unless_field",
        &UNLESS.replace("quality_attribute", "atribute"),
    );
    assert_eq!(field.len(), 1, "{field:?}");
    for part in ["'sel'", "`unless` field 'atribute'", "exempts nothing"] {
        assert!(field[0].contains(part), "{part}: {field:?}");
    }
    let value = dead(
        "unless_value",
        &UNLESS.replace("[usability]", "[usability, usabilty]"),
    );
    assert_eq!(value.len(), 1, "{value:?}");
    for part in ["'sel'", "`unless` value 'usabilty'", "exempts nothing"] {
        assert!(value[0].contains(part), "{part}: {value:?}");
    }
}

#[trace("FR-058-AC-60")]
#[test]
fn a_malformed_unless_drops_its_relation_alone() {
    let kept =
        "  - {name: kept, from: NFR, edges: [mitigates], to: [Threat], direction: outgoing, \
                check: kept-check}\n";
    for (i, bad) in [
        "~",
        "usability",
        "{values: [a]}",
        "{field: ' ', values: [a]}",
        "{field: 1, values: [a]}",
        "{field: f}",
        "{field: f, values: []}",
        "{field: f, values: a}",
        "{field: f, values: [' ']}",
        "{field: f, values: [a, ' A ']}",
        "{field: f, values: [a], none_of: [b]}",
    ]
    .iter()
    .enumerate()
    {
        let yaml = format!("    unless: {bad}\n{kept}");
        let registry =
            Registry::load_module(&module_with(&format!("unless_bad_{i}"), &yaml)).expect("load");
        let (kind, item, reason) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!((kind, item.as_str()), ("required_relation", "sel"));
        assert!(reason.contains("`unless`"), "{bad}: {reason}");
        let relations = &registry.traceability().expect("model").required_relations;
        assert_eq!(relations.len(), 1, "{bad}");
        assert_eq!(relations[0].name, "kept");
    }
}

#[trace("FR-058-AC-62")]
#[test]
fn an_unless_that_exempts_all_that_where_selects_drops_the_relation() {
    let load = |tag: &str, selected: &str, field: &str, exempt: &str| {
        let yaml = format!(
            "    where: {{field: quality_attribute, values: {selected}}}\n    \
             unless: {{field: {field}, values: {exempt}}}\n"
        );
        Registry::load_module(&module_with(tag, &yaml)).expect("load")
    };
    for (i, (selected, exempt)) in [
        ("[security]", "[security]"),
        ("[security]", "[usability, ' Security ']"),
        ("[security, usability]", "[usability, security]"),
    ]
    .iter()
    .enumerate()
    {
        let registry = load(
            &format!("unless_all_{i}"),
            selected,
            "quality_attribute",
            exempt,
        );
        let (kind, item, reason) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!((kind, item.as_str()), ("required_relation", "sel"));
        assert!(
            reason.contains("`unless` that exempts every value"),
            "{reason}"
        );
    }
    for (i, (field, exempt)) in [
        ("quality_attribute", "[usability]"),
        ("stage", "[security, usability]"),
    ]
    .iter()
    .enumerate()
    {
        let registry = load(
            &format!("unless_some_{i}"),
            "[security, usability]",
            field,
            exempt,
        );
        assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    }
}
