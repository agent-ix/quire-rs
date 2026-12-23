//! FR-058-AC-49..52 — the `to_where` target-side selector on a required
//! relation. Kinds, verbs and fields all come from manifests written here
//! (FR-058-CON-4).

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::assurance::RelationAvailability;
use quire_rs::corpus::walk::load_repo;
use quire_rs::corpus::{relation_report, LinkedEntry, RelationReportMember, RowState};
use quire_rs::symbols::extract_tree;
use quire_rs::symbols::trace::SymbolGraph;
use quire_rs::{
    build_assurance_export, validate_bundle_at, AssuranceInput, BundlePosture, BundleReport,
    Registry, Spec,
};

const KINDS: [&str; 4] = ["Ctl", "Haz", "Est", "Req"];

const TO_WHERE: &str = "    to_where: { field: phase, values: [post_control] }\n";

fn tmpdir(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "quire_reqrel_to_where_{tag}_{}",
        std::process::id()
    ));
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

/// A module with one relation: `Ctl` documents need an incoming `satisfies`
/// edge from a `Req`, narrowed by `extra` (the `to_where`/`where` lines).
fn module_with(tag: &str, extra: &str) -> PathBuf {
    module_in(tag, extra, "incoming", "[Req]")
}

fn module_in(tag: &str, extra: &str, direction: &str, to: &str) -> PathBuf {
    let dir = tmpdir(&format!("mod_{tag}"));
    let mut archetypes = String::new();
    for kind in KINDS {
        write(
            &dir,
            &format!("schemas/{kind}.schema.json"),
            r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object"}"#,
        );
        archetypes.push_str(&format!(
            "- kind: {kind}\n  name: {kind}\n  frontmatter_schema_ref: schemas/{kind}.schema.json\n"
        ));
    }
    write(
        &dir,
        "manifest.yaml",
        &format!(
            "name: when-any-{tag}\nversion: 0.1.0\ndescription: d\narchetypes:\n{archetypes}traceability:\n  required_relations:\n  - name: ctl-has-req\n    from: Ctl\n{extra}    edges: [satisfies]\n    to: {to}\n    direction: {direction}\n    check: ctl-without-req\n"
        ),
    );
    dir
}

fn doc(id: &str, kind: &str, extra_fm: &str, edges: &[(&str, &str)]) -> String {
    let relationships = if edges.is_empty() {
        String::new()
    } else {
        let rows: String = edges
            .iter()
            .map(|(verb, target)| format!("  - target: \"{target}\"\n    type: \"{verb}\"\n"))
            .collect();
        format!("relationships:\n{rows}")
    };
    format!("---\nid: {id}\ntype: {kind}\ntitle: T\n{extra_fm}{relationships}---\n\n## Description\n\nText.\n")
}

fn put(root: &Path, id: &str, kind: &str, edges: &[(&str, &str)]) {
    write(root, &format!("{id}.md"), &doc(id, kind, "", edges));
}

fn reported(root: &Path, registry: &Registry) -> Vec<String> {
    let report = validate_bundle_at(root, registry, BundlePosture::Okf);
    ids(&report, "ctl-without-req")
}

fn ids(report: &BundleReport, reason: &str) -> Vec<String> {
    let mut v: Vec<String> = report
        .errors
        .iter()
        .chain(report.warnings.iter())
        .filter(|f| f.reason == reason)
        .map(|f| f.message.split('\'').nth(1).unwrap_or("").to_string())
        .collect();
    v.sort();
    v
}

fn req(id: &str, phase: Option<&str>, edges: &[(&str, &str)]) -> String {
    let fm = phase.map_or(String::new(), |p| format!("phase: {p}\n"));
    doc(id, "Req", &fm, edges)
}

#[trace("FR-058-AC-49")]
#[test]
fn tc_to_where_only_counts_edges_from_a_selected_counterpart() {
    let dir = module_with("sel", TO_WHERE);
    let registry = Registry::load_module(&dir).expect("load");
    let root = tmpdir("sel");
    // Satisfied by a post-control (case and whitespace folded) estimate.
    put(&root, "C-1", "Ctl", &[]);
    write(
        &root,
        "R-1.md",
        &req("R-1", Some("\" Post_Control \""), &[("satisfies", "C-1")]),
    );
    // Only a pre-control, a phase-less and a non-string counterpart.
    put(&root, "C-2", "Ctl", &[]);
    write(
        &root,
        "R-2.md",
        &req("R-2", Some("pre_control"), &[("satisfies", "C-2")]),
    );
    put(&root, "C-3", "Ctl", &[]);
    write(&root, "R-3.md", &req("R-3", None, &[("satisfies", "C-3")]));
    put(&root, "C-4", "Ctl", &[]);
    write(
        &root,
        "R-4.md",
        &req("R-4", Some("[post_control]"), &[("satisfies", "C-4")]),
    );
    // A pre-control and a post-control counterpart: the post one satisfies.
    put(&root, "C-5", "Ctl", &[]);
    write(
        &root,
        "R-5.md",
        &req("R-5", Some("pre_control"), &[("satisfies", "C-5")]),
    );
    write(
        &root,
        "R-6.md",
        &req("R-6", Some("post_control"), &[("satisfies", "C-5")]),
    );
    assert_eq!(reported(&root, &registry), ["C-2", "C-3", "C-4"]);
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

#[trace("FR-058-AC-49")]
#[test]
fn tc_without_to_where_the_phase_is_irrelevant() {
    let dir = module_with("none", "");
    let registry = Registry::load_module(&dir).expect("load");
    let root = tmpdir("none");
    put(&root, "C-1", "Ctl", &[]);
    write(
        &root,
        "R-1.md",
        &req("R-1", Some("pre_control"), &[("satisfies", "C-1")]),
    );
    assert_eq!(reported(&root, &registry), Vec::<String>::new());
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

#[trace("FR-058-AC-50")]
#[test]
fn tc_a_malformed_to_where_drops_the_relation_naming_relation_and_to_where() {
    let bad = [
        "    to_where: phase\n",
        "    to_where: null\n",
        "    to_where: { values: [a] }\n",
        "    to_where: { field: phase }\n",
        "    to_where: { field: \" \", values: [a] }\n",
        "    to_where: { field: phase, values: [] }\n",
        "    to_where: { field: phase, values: [a, A] }\n",
        "    to_where: { field: phase, values: [a], extra: 1 }\n",
    ];
    for (n, yaml) in bad.iter().enumerate() {
        let dir = module_with(&format!("bad_{n}"), yaml);
        let registry = Registry::load_module(&dir)
            .unwrap_or_else(|e| panic!("{yaml:?} must drop the relation, not the module: {e}"));
        let (kind, item, err) = crate::declaration_drop::sole_drop(&registry);
        assert_eq!((kind, item.as_str()), ("required_relation", "ctl-has-req"));
        assert!(
            err.contains("'ctl-has-req'") && err.contains("`to_where`"),
            "{yaml:?} -> {err}"
        );
        fs::remove_dir_all(&dir).ok();
    }
}

/// The full finding messages of the relation, keyed by document id.
fn messages(root: &Path, registry: &Registry) -> Vec<(String, String)> {
    let report = validate_bundle_at(root, registry, BundlePosture::Okf);
    let mut found: Vec<(String, String)> = report
        .errors
        .iter()
        .chain(report.warnings.iter())
        .filter(|f| f.reason == "ctl-without-req")
        .map(|f| {
            (
                f.message.split('\'').nth(1).unwrap_or("").to_string(),
                f.message.clone(),
            )
        })
        .collect();
    found.sort();
    found
}

fn ctl(id: &str, class: &str, edges: &[(&str, &str)]) -> String {
    doc(id, "Ctl", &format!("class: {class}\n"), edges)
}

#[trace("FR-058-AC-49", "FR-058-AC-51")]
#[test]
fn tc_to_where_under_either_counts_both_edge_directions() {
    let dir = module_in("either", TO_WHERE, "either", "[Req]");
    let registry = Registry::load_module(&dir).expect("load");
    let root = tmpdir("either");
    // Outgoing from the obliged document.
    put(&root, "C-1", "Ctl", &[("satisfies", "R-1")]);
    write(&root, "R-1.md", &req("R-1", Some("post_control"), &[]));
    put(&root, "C-2", "Ctl", &[("satisfies", "R-2")]);
    write(&root, "R-2.md", &req("R-2", Some("pre_control"), &[]));
    // Incoming to the obliged document.
    put(&root, "C-3", "Ctl", &[]);
    write(
        &root,
        "R-3.md",
        &req("R-3", Some("post_control"), &[("satisfies", "C-3")]),
    );
    put(&root, "C-4", "Ctl", &[]);
    write(&root, "R-4.md", &req("R-4", None, &[("satisfies", "C-4")]));
    let found = messages(&root, &registry);
    let ids: Vec<&str> = found.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["C-2", "C-4"]);
    assert!(
        found[0].1.contains("`to_where`") && found[0].1.contains("'R-2' ('pre_control')"),
        "{}",
        found[0].1
    );
    assert!(found[0].1.contains("'post_control'"), "{}", found[0].1);
    assert!(found[1].1.contains("'R-4' (absent)"), "{}", found[1].1);
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

#[trace("FR-058-AC-51")]
#[test]
fn tc_the_incoming_finding_names_the_rejected_counterpart_and_value() {
    let dir = module_with("msg", TO_WHERE);
    let registry = Registry::load_module(&dir).expect("load");
    let root = tmpdir("msg");
    put(&root, "C-1", "Ctl", &[]);
    write(
        &root,
        "R-1.md",
        &req("R-1", Some("pre_control"), &[("satisfies", "C-1")]),
    );
    let found = messages(&root, &registry);
    assert_eq!(found.len(), 1);
    assert!(
        found[0].1.contains("'R-1' ('pre_control')") && found[0].1.contains("`phase`"),
        "{}",
        found[0].1
    );
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

#[trace("FR-058-AC-49")]
#[test]
fn tc_where_narrows_the_obliged_side_while_to_where_narrows_the_far_end() {
    let extra = format!("    where: {{ field: class, values: [safety] }}\n{TO_WHERE}");
    let dir = module_with("both", &extra);
    let registry = Registry::load_module(&dir).expect("load");
    let root = tmpdir("both");
    let pre = |id: &str, ctl_id: &str| req(id, Some("pre_control"), &[("satisfies", ctl_id)]);
    let post = |id: &str, ctl_id: &str| req(id, Some("post_control"), &[("satisfies", ctl_id)]);
    // Obliged, far end rejected: reported.
    write(&root, "C-1.md", &ctl("C-1", "safety", &[]));
    write(&root, "R-1.md", &pre("R-1", "C-1"));
    // Not obliged, far end rejected: not reported.
    write(&root, "C-2.md", &ctl("C-2", "other", &[]));
    write(&root, "R-2.md", &pre("R-2", "C-2"));
    // Obliged, far end selected: satisfied.
    write(&root, "C-3.md", &ctl("C-3", "safety", &[]));
    write(&root, "R-3.md", &post("R-3", "C-3"));
    assert_eq!(reported(&root, &registry), ["C-1"]);
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

/// `to: []` with `to_where`: a rejected counterpart (C-1), a dangling edge
/// (C-2) and a selected counterpart (C-3).
fn any_target_corpus(tag: &str) -> (PathBuf, PathBuf, Registry) {
    let dir = module_in(tag, TO_WHERE, "outgoing", "[]");
    let registry = Registry::load_module(&dir).expect("load");
    let root = tmpdir(tag);
    put(&root, "C-1", "Ctl", &[("satisfies", "R-1")]);
    write(&root, "R-1.md", &req("R-1", Some("pre_control"), &[]));
    put(&root, "C-2", "Ctl", &[("satisfies", "R-404")]);
    put(&root, "C-3", "Ctl", &[("satisfies", "R-3")]);
    write(&root, "R-3.md", &req("R-3", Some("post_control"), &[]));
    (dir, root, registry)
}

#[trace("FR-058-AC-52", "FR-084-AC-32")]
#[test]
fn tc_the_report_row_honours_to_where() {
    let (dir, root, registry) = any_target_corpus("rep");
    let spec = Spec::from_path(&root);
    let report = relation_report(
        &spec,
        &registry,
        &[RelationReportMember {
            root: &root,
            matrix: &[],
            unread_sources: &[],
        }],
        &[],
    )
    .expect("report");
    let rows = &report.relations[0].rows;
    let row = |id: &str| rows.iter().find(|r| r.document.id == id).expect("row");

    let rejected = row("C-1");
    assert_eq!(rejected.state, RowState::Uncovered);
    assert!(rejected.linked.is_empty());
    assert_eq!(rejected.to_rejected.len(), 1);
    assert_eq!(rejected.to_rejected[0].id, "R-1");
    assert_eq!(rejected.to_rejected[0].field, "phase");
    assert_eq!(
        rejected.to_rejected[0].value,
        Some(serde_json::json!("pre_control"))
    );

    // A dangling edge is neither a link nor a satisfaction under `to_where`.
    let dangling = row("C-2");
    assert_eq!(dangling.state, RowState::Uncovered);
    assert!(dangling.linked.is_empty());
    assert_eq!(dangling.dangling.len(), 1);
    assert!(dangling.to_rejected.is_empty());

    let selected = row("C-3");
    assert_eq!(selected.state, RowState::Covered);
    assert!(matches!(
        selected.linked.as_slice(),
        [LinkedEntry::Resolved { .. }]
    ));
    assert!(selected.to_rejected.is_empty());

    // The serialized row carries `to_rejected` only when something was rejected.
    let json = serde_json::to_value(&report).expect("serialize");
    let json_rows = json["relations"][0]["rows"].as_array().expect("rows");
    let json_row = |id: &str| {
        json_rows
            .iter()
            .find(|r| r["document"]["id"] == id)
            .expect("row")
    };
    assert_eq!(
        json_row("C-1")["to_rejected"],
        serde_json::json!([{ "id": "R-1", "field": "phase", "value": "pre_control" }])
    );
    assert!(json_row("C-2").get("to_rejected").is_none());
    assert!(json_row("C-3").get("to_rejected").is_none());
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

#[trace("FR-058-AC-52")]
#[test]
fn tc_the_assurance_projection_honours_to_where() {
    let (dir, root, registry) = any_target_corpus("assur");
    let spec = Spec::from_repo(load_repo(&root));
    let symbols = extract_tree(&root);
    let export = build_assurance_export(AssuranceInput {
        spec: &spec,
        registry: &registry,
        corpus_root: root.as_path(),
        symbols: &symbols,
        symbol_graph: &SymbolGraph::default(),
    })
    .expect("export");
    let rows: Vec<_> = export
        .relation_observations
        .iter()
        .map(|o| (o.subject.as_deref(), o.availability))
        .collect();
    assert_eq!(
        rows,
        vec![
            (Some("C-1"), RelationAvailability::Missing),
            (Some("C-2"), RelationAvailability::Missing),
            (Some("C-3"), RelationAvailability::Available),
        ]
    );
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}

#[trace("FR-084-AC-32", "FR-058-AC-51")]
#[test]
fn tc_rejected_counterparts_are_ordered_by_id_not_by_file_path() {
    let dir = module_with("order", TO_WHERE);
    let registry = Registry::load_module(&dir).expect("load");
    let root = tmpdir("order");
    put(&root, "C-1", "Ctl", &[]);
    // File-path order (a, b) is the reverse of id order (R-2, R-9).
    write(
        &root,
        "a.md",
        &req("R-9", Some("pre_control"), &[("satisfies", "C-1")]),
    );
    write(
        &root,
        "b.md",
        &req("R-2", Some("pre_control"), &[("satisfies", "C-1")]),
    );
    let spec = Spec::from_path(&root);
    let report = relation_report(
        &spec,
        &registry,
        &[RelationReportMember {
            root: &root,
            matrix: &[],
            unread_sources: &[],
        }],
        &[],
    )
    .expect("report");
    let ids: Vec<&str> = report.relations[0].rows[0]
        .to_rejected
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(ids, ["R-2", "R-9"]);
    let found = messages(&root, &registry);
    let message = &found[0].1;
    assert!(message.find("'R-2'") < message.find("'R-9'"), "{message}");
    fs::remove_dir_all(&root).ok();
    fs::remove_dir_all(&dir).ok();
}
