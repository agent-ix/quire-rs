//! FR-026-AC-15..16 — a frontmatter field a module declares as a reference
//! field reads as the same targets written as `ix://` body links.

use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::symbols::trace::SymbolGraph;
use quire_rs::{
    compute_coverage, parse_document, relation_report, validate_corpus, BundlePosture,
    CorpusMember, LoadedDocument, Registry, RelationReportMember, RepoLoad, Spec,
};

fn registry() -> Registry {
    Registry::load_module(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/declared-reference-fields"),
    )
    .expect("load fixture module")
}

fn roots() -> [PathBuf; 2] {
    [PathBuf::from("/nowhere/a"), PathBuf::from("/nowhere/b")]
}

fn doc(root: &Path, id: &str, frontmatter: &str, body: &str) -> LoadedDocument {
    let text = format!("---\nid: {id}\ntitle: {id}\n{frontmatter}---\n{body}");
    LoadedDocument::from_parsed(
        root.join(format!("spec/{id}.md")),
        id.to_string(),
        None,
        parse_document(&text),
    )
}

const SOUP: &str = "type: soup_record\nobject: soup_record\n";

/// Members `acme/a` (FR-001, NFR-001, one SOUP record) and `acme/b` (FR-002).
fn corpus(soup_frontmatter: &str, soup_body: &str) -> Spec {
    let [a, b] = roots();
    let member = |identity: &str, documents| CorpusMember {
        identity: Some(identity.to_string()),
        load: RepoLoad {
            documents,
            diagnostics: Vec::new(),
        },
    };
    Spec::from_members(vec![
        member(
            "acme/a",
            vec![
                doc(&a, "FR-001", "type: FR\n", ""),
                doc(&a, "NFR-001", "type: NFR\n", ""),
                doc(
                    &a,
                    "SOUP-001",
                    &format!("{SOUP}{soup_frontmatter}"),
                    soup_body,
                ),
            ],
        ),
        member("acme/b", vec![doc(&b, "FR-002", "type: FR\n", "")]),
    ])
    .expect("corpus")
}

fn serves(targets: &[&str]) -> Spec {
    let list: String = targets.iter().map(|t| format!("  - {t}\n")).collect();
    corpus(&format!("serves:\n{list}"), "")
}

fn links(targets: &[&str]) -> Spec {
    let body: String = targets.iter().map(|t| format!("[t]({t})\n")).collect();
    corpus("", &body)
}

/// Everything read from a corpus: edges, findings, relation rows and coverage.
fn observed(spec: &Spec) -> (String, String, String, String) {
    let registry = registry();
    let [a, b] = roots();
    let (a_spec, b_spec) = (a.join("spec"), b.join("spec"));
    let findings = validate_corpus(
        spec,
        &registry,
        BundlePosture::Okf,
        &[(&a_spec, &a), (&b_spec, &b)],
    )
    .expect("validate");
    let members = [&a, &b].map(|root| RelationReportMember {
        root,
        matrix: &[],
        unread_sources: &[],
    });
    let rows = relation_report(spec, &registry, &members, &[]).expect("relation report");
    let coverage =
        compute_coverage(spec, &registry, &SymbolGraph::default(), &a).expect("coverage");
    (
        format!("{:?}", spec.with_reference_fields(&registry).edges()),
        format!("{findings:?}"),
        format!("{rows:?}"),
        format!("{coverage:?}"),
    )
}

#[trace("FR-026-AC-15", "FR-026-AC-16")]
#[test]
fn a_declared_list_reads_as_body_links_do() {
    // An FR, an NFR, a requirement of the second repository and a miss.
    let targets = [
        "ix://acme/a/FR-001",
        "ix://acme/a/NFR-001",
        "ix://acme/b/FR-002",
        "ix://acme/a/FR-404",
    ];
    let declared = serves(&targets);
    let linked = links(&targets);
    assert_eq!(observed(&declared), observed(&linked));

    let registry = registry();
    let resolved = declared.with_reference_fields(&registry);
    assert_eq!(resolved.edges().len(), 4);
    let (_, findings, _, _) = observed(&declared);
    assert!(findings.contains("FR-404"), "{findings}");
    assert!(
        !findings.contains("soup-serves-no-requirement"),
        "{findings}"
    );
    assert!(!findings.contains("-unserved"), "{findings}");

    // The same targets in the field and the body are one edge each.
    let both = corpus("serves: ix://acme/a/FR-001\n", "[t](ix://acme/a/FR-001)\n");
    assert_eq!(both.with_reference_fields(&registry).edges().len(), 1);
}

#[trace("FR-026-AC-15")]
#[test]
fn a_field_no_module_declares_gives_no_edge() {
    let spec = corpus("supersedes:\n  - ix://acme/a/FR-001\n", "");
    let registry = registry();
    assert!(spec.with_reference_fields(&registry).edges().is_empty());
    assert_eq!(observed(&spec), observed(&corpus("", "")));
}
