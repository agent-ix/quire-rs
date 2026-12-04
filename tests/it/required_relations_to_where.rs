//! FR-058-AC-49..50 — the `to_where` target-side selector on a required
//! relation. Kinds, verbs and fields all come from manifests written here
//! (FR-058-CON-4).

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::{validate_bundle_at, BundlePosture, BundleReport, Registry};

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
            "name: when-any-{tag}\nversion: 0.1.0\ndescription: d\narchetypes:\n{archetypes}traceability:\n  required_relations:\n  - name: ctl-has-req\n    from: Ctl\n{extra}    edges: [satisfies]\n    to: [Req]\n    direction: incoming\n    check: ctl-without-req\n"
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
