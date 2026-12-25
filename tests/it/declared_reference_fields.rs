//! FR-026-AC-15..16 — a frontmatter field a module declares as a reference
//! field reads as the same targets written as `ix://` body links.

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::assurance::AssuranceRelation;
use quire_rs::symbols::trace::SymbolGraph;
use quire_rs::symbols::SymbolExtraction;
use quire_rs::{
    build_assurance_export, compute_coverage, design_join, parse_document, relation_report,
    validate_bundle, validate_corpus, AssuranceInput, BundlePosture, CorpusMember, LoadedDocument,
    Registry, RelationReportMember, RepoLoad, Spec,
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

fn member(identity: &str, documents: Vec<LoadedDocument>) -> CorpusMember {
    CorpusMember {
        identity: Some(identity.to_string()),
        load: RepoLoad {
            documents,
            diagnostics: Vec::new(),
        },
    }
}

/// `acme/a`: FR-001, NFR-001 and one SOUP record.
fn member_a(soup_frontmatter: &str, soup_body: &str) -> CorpusMember {
    let [a, _] = roots();
    let soup = format!("{SOUP}{soup_frontmatter}");
    member(
        "acme/a",
        vec![
            doc(&a, "FR-001", "type: FR\n", ""),
            doc(&a, "NFR-001", "type: NFR\n", ""),
            doc(&a, "SOUP-001", &soup, soup_body),
        ],
    )
}

/// Members `acme/a` and `acme/b` (FR-002).
fn corpus(soup_frontmatter: &str, soup_body: &str) -> Spec {
    let [_, b] = roots();
    Spec::from_members(vec![
        member_a(soup_frontmatter, soup_body),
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

/// The readers that take one repository: bundle validation, the design join
/// and the assurance export.
#[trace("FR-026-AC-15", "FR-026-AC-16")]
#[test]
fn a_declared_list_reads_as_body_links_do_in_one_repository() {
    let targets = [
        "ix://acme/a/FR-001",
        "ix://acme/a/NFR-001",
        "ix://acme/a/FR-404",
    ];
    let list: String = targets.iter().map(|t| format!("  - {t}\n")).collect();
    let body: String = targets.iter().map(|t| format!("[t]({t})\n")).collect();
    let one = |member| Spec::from_members(vec![member]).expect("corpus");
    let declared = one(member_a(&format!("serves:\n{list}"), ""));
    let linked = one(member_a("", &body));

    let registry = registry();
    let [a, _] = roots();
    let a_spec = a.join("spec");

    let bundle = |spec: &Spec| {
        let report = validate_bundle(spec, &registry, BundlePosture::Okf, &a_spec, &a);
        format!("{report:?}")
    };
    assert_eq!(bundle(&declared), bundle(&linked));

    let members = [RelationReportMember {
        root: &a,
        matrix: &[],
        unread_sources: &[],
    }];
    let join = |spec: &Spec| {
        let report = design_join(spec, &registry, &members).expect("design join");
        assert_eq!(report.relations.len(), 1);
        format!("{report:?}")
    };
    assert_eq!(join(&declared), join(&linked));

    // Locator lines differ between a field and a body link, so compare the rest.
    let symbols = SymbolExtraction::default();
    let export = |spec: &Spec| {
        let export = build_assurance_export(AssuranceInput {
            spec,
            registry: &registry,
            corpus_root: &a_spec,
            symbols: &symbols,
            symbol_graph: &SymbolGraph::default(),
        })
        .expect("assurance export");
        let relations: Vec<_> = export
            .relations
            .into_iter()
            .filter_map(|relation| match relation {
                AssuranceRelation::Corpus {
                    source,
                    target,
                    edge_type,
                    resolution,
                    ..
                } => Some((source, target, edge_type, resolution)),
                AssuranceRelation::Verifies { .. } | AssuranceRelation::Implements { .. } => None,
            })
            .collect();
        (relations, export.relation_observations)
    };
    assert_eq!(export(&declared), export(&linked));
}

#[trace("FR-026-AC-15")]
#[test]
fn a_field_no_module_declares_gives_no_edge() {
    let spec = corpus("supersedes:\n  - ix://acme/a/FR-001\n", "");
    let registry = registry();
    assert!(spec.with_reference_fields(&registry).edges().is_empty());
    assert_eq!(observed(&spec), observed(&corpus("", "")));
}

#[trace("FR-026-AC-15")]
#[test]
fn either_of_type_and_object_declares_the_field() {
    let registry = registry();
    let [a, _] = roots();
    for names in [
        "type: soup_record\n",
        "type: FR\nobject: soup_record\n",
        "type: soup_record\nobject: FR\n",
    ] {
        let spec = Spec::from_members(vec![member(
            "acme/a",
            vec![
                doc(&a, "FR-001", "type: FR\n", ""),
                doc(&a, "SOUP-001", &format!("{names}serves: FR-001\n"), ""),
            ],
        )])
        .expect("corpus");
        let resolved = spec.with_reference_fields(&registry);
        assert_eq!(resolved.edges().len(), 1, "{names}");
    }
}

#[trace("FR-026-AC-15")]
#[test]
fn a_declared_field_is_not_held_to_the_edge_target_vocabulary() {
    let manifest = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/declared-reference-fields/manifest.yaml"),
    )
    .expect("fixture manifest")
    .replace(
        "- name: soup_record\n",
        "- name: soup_record\n  allowed_links:\n    references: [FR]\n",
    );
    let module = tempfile::tempdir().expect("tempdir");
    fs::write(module.path().join("manifest.yaml"), manifest).expect("write");
    let registry = Registry::load_module(module.path()).expect("module");
    let [a, _] = roots();
    let findings = |frontmatter: &str| {
        let corpus = Spec::from_members(vec![member(
            "acme/a",
            vec![
                doc(&a, "NFR-001", "type: NFR\n", ""),
                doc(&a, "SOUP-001", &format!("{SOUP}{frontmatter}"), ""),
            ],
        )])
        .expect("corpus");
        let spec = corpus.with_reference_fields(&registry);
        assert_eq!(spec.edges().len(), 1, "{frontmatter}");
        let root = a.join("spec");
        format!(
            "{:?}",
            validate_bundle(&spec, &registry, BundlePosture::Okf, &root, &a)
        )
    };
    let authored = findings("relationships:\n  - target: NFR-001\n    type: references\n");
    assert!(authored.contains("type 'NFR'"), "{authored}");
    let declared = findings("serves: NFR-001\n");
    assert!(!declared.contains("type 'NFR'"), "{declared}");
}
