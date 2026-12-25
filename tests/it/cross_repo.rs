//! FR-085 — cross-repository edge resolution and corpus validation.
//!
//! Each repository is built on disk under `<DIR>/spec`, loaded as a corpus
//! member, and validated with the `(<DIR>/spec, <DIR>)` root pair.

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quire_rs::corpus::{
    validate_bundle, validate_corpus, CorpusError, CorpusMember, Resolution, Spec,
};
use quire_rs::grammar::{GrammarSeverityLevel, GrammarSeverityMap};
use quire_rs::{BundleFinding, BundlePosture, BundleReport, Diagnostic, Registry};
use tempfile::TempDir;

/// A document: `relationships` are `(verb, target)` pairs, `body` free text.
fn doc(id: &str, ty: &str, relationships: &[(&str, &str)], body: &str) -> String {
    let mut front = format!("---\nid: {id}\ntype: {ty}\ntitle: {id}\n");
    if !relationships.is_empty() {
        front.push_str("relationships:\n");
        for (verb, target) in relationships {
            front.push_str(&format!("  - target: \"{target}\"\n    type: \"{verb}\"\n"));
        }
    }
    format!("{front}---\n\n# {id}\n\n{body}\n")
}

/// A repository directory: `files` are `(path under spec/, text)`.
fn repo(files: &[(&str, String)]) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    for (rel, text) in files {
        let path = dir.path().join("spec").join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }
    dir
}

fn member(dir: &TempDir, identity: Option<&str>) -> CorpusMember {
    CorpusMember {
        identity: identity.map(str::to_string),
        load: quire_rs::corpus::walk::load_repo(&dir.path().join("spec")),
    }
}

fn corpus(members: &[(&TempDir, &str)]) -> Spec {
    Spec::from_members(members.iter().map(|(d, id)| member(d, Some(id))).collect())
        .expect("corpus builds")
}

fn registry() -> Registry {
    Registry::load_module(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/cross-repo"),
    )
    .expect("fixture module loads")
}

fn roots(dirs: &[&TempDir]) -> Vec<(PathBuf, PathBuf)> {
    dirs.iter()
        .map(|d| (d.path().join("spec"), d.path().to_path_buf()))
        .collect()
}

fn validate(corpus: &Spec, registry: &Registry, dirs: &[&TempDir]) -> BundleReport {
    let pairs = roots(dirs);
    let refs: Vec<(&Path, &Path)> = pairs
        .iter()
        .map(|(d, r)| (d.as_path(), r.as_path()))
        .collect();
    validate_corpus(corpus, registry, BundlePosture::Okf, &refs).expect("validates")
}

fn found<'r>(report: &'r BundleReport, reason: &str) -> Vec<&'r BundleFinding> {
    report
        .errors
        .iter()
        .chain(&report.warnings)
        .filter(|f| f.reason == reason)
        .collect()
}

/// o/b holds a hazard and a non-hazard note; o/a holds three requirements: one
/// that mitigates the hazard, one whose target id is absent from o/b, and one
/// whose target is the wrong kind.
fn two_repo_fixture() -> (TempDir, TempDir) {
    let a = repo(&[
        (
            "REQ-001.md",
            doc(
                "REQ-001",
                "Req",
                &[("mitigates", "ix://o/b/spec/HAZ-001")],
                "",
            ),
        ),
        (
            "REQ-002.md",
            doc(
                "REQ-002",
                "Req",
                &[("mitigates", "ix://o/b/spec/HAZ-404")],
                "",
            ),
        ),
        (
            "REQ-003.md",
            doc(
                "REQ-003",
                "Req",
                &[("mitigates", "ix://o/b/spec/NOTE-001")],
                "",
            ),
        ),
    ]);
    let b = repo(&[
        ("HAZ-001.md", doc("HAZ-001", "Haz", &[], "")),
        ("NOTE-001.md", doc("NOTE-001", "Note", &[], "")),
    ]);
    (a, b)
}

#[trace("FR-085-AC-1")]
#[test]
fn a_cross_member_edge_resolves_and_is_in_the_targets_incoming_set() {
    let (a, b) = two_repo_fixture();
    let corpus = corpus(&[(&a, "o/a"), (&b, "o/b")]);

    let out = corpus.outgoing("REQ-001");
    let edge = out
        .iter()
        .find(|e| e.edge_type == "mitigates")
        .expect("mitigates edge");
    assert_eq!(edge.resolution, Resolution::Resolved);
    assert_eq!(edge.source_repo.as_deref(), Some("o/a"));
    assert_eq!(edge.target_repo.as_deref(), Some("o/b"));

    let incoming = corpus.referencing("HAZ-001");
    let reached = incoming
        .iter()
        .find(|e| e.edge_type == "mitigates")
        .expect("in the target's incoming set");
    assert_eq!(reached.source, "REQ-001");
    assert_eq!(reached.source_repo.as_deref(), Some("o/a"));
}

#[trace("FR-085-AC-2")]
#[test]
fn a_cross_member_mitigation_satisfies_the_incoming_relation_and_needs_the_member() {
    let (a, b) = two_repo_fixture();
    let registry = registry();

    let both = validate(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry, &[&a, &b]);
    let unmitigated: Vec<_> = found(&both, "unmitigated-haz");
    assert!(
        unmitigated.is_empty(),
        "HAZ-001 is mitigated: {unmitigated:?}"
    );

    // Without the mitigating member the hazard is unmitigated.
    let alone = validate(&corpus(&[(&b, "o/b")]), &registry, &[&b]);
    let unmitigated = found(&alone, "unmitigated-haz");
    assert_eq!(unmitigated.len(), 1, "{unmitigated:?}");
    assert!(unmitigated[0].message.contains("HAZ-001"));

    // Without o/b the requirement's edge leaves the corpus and cannot satisfy.
    let without_b = validate(&corpus(&[(&a, "o/a")]), &registry, &[&a]);
    let unmet: Vec<_> = found(&without_b, "req-no-haz")
        .into_iter()
        .map(|f| f.message.clone())
        .collect();
    assert!(unmet.iter().any(|m| m.contains("REQ-001")), "{unmet:?}");
}

#[trace("FR-085-AC-3")]
#[test]
fn a_cross_member_mitigation_satisfies_the_outgoing_relation() {
    let (a, b) = two_repo_fixture();
    let report = validate(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry(), &[&a, &b]);
    let unmet: Vec<&str> = found(&report, "req-no-haz")
        .iter()
        .map(|f| f.message.as_str())
        .collect();
    assert!(!unmet.iter().any(|m| m.contains("'REQ-001'")), "{unmet:?}");
}

#[trace("FR-085-AC-4")]
#[test]
fn an_id_absent_from_a_loaded_member_is_dangling_and_named_as_authored() {
    let (a, b) = two_repo_fixture();
    let corpus = corpus(&[(&a, "o/a"), (&b, "o/b")]);

    let out = corpus.outgoing("REQ-002");
    let edge = out
        .iter()
        .find(|e| e.edge_type == "mitigates")
        .expect("mitigates edge");
    assert_eq!(edge.resolution, Resolution::Dangling);
    assert_eq!(edge.references, vec!["ix://o/b/spec/HAZ-404".to_string()]);

    let report = validate(&corpus, &registry(), &[&a, &b]);
    let unmet = found(&report, "req-no-haz");
    let named = unmet
        .iter()
        .find(|f| f.message.contains("'REQ-002'"))
        .expect("REQ-002 is unsatisfied");
    assert!(
        named.message.contains("'ix://o/b/spec/HAZ-404'"),
        "{}",
        named.message
    );
}

#[trace("FR-085-AC-5")]
#[test]
fn an_authority_no_member_declares_is_dangling_even_when_the_id_exists() {
    let a = repo(&[
        (
            "REQ-001.md",
            doc(
                "REQ-001",
                "Req",
                &[("mitigates", "ix://o/c/spec/HAZ-001")],
                "",
            ),
        ),
        ("HAZ-001.md", doc("HAZ-001", "Haz", &[], "")),
    ]);
    let b = repo(&[("HAZ-002.md", doc("HAZ-002", "Haz", &[], ""))]);
    let corpus = corpus(&[(&a, "o/a"), (&b, "o/b")]);
    assert!(corpus
        .outgoing("REQ-001")
        .iter()
        .all(|e| e.resolution == Resolution::Dangling));
}

#[trace("FR-085-AC-6")]
#[test]
fn a_wrong_kind_target_is_reported_as_a_kind_mismatch_across_and_within_members() {
    let (a, b) = two_repo_fixture();
    let report = validate(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry(), &[&a, &b]);

    let mismatches = found(&report, "target-kind-mismatch");
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    let message = &mismatches[0].message;
    for expected in [
        "REQ-003",
        "o/b:NOTE-001",
        "'Note'",
        "Haz",
        "req-mitigates",
        "mitigates",
    ] {
        assert!(
            message.contains(expected),
            "{expected} missing from {message}"
        );
    }
    // The mismatched edge does not satisfy the relation.
    assert!(found(&report, "req-no-haz")
        .iter()
        .any(|f| f.message.contains("'REQ-003'")));

    // The same finding within one member, naming no other repo.
    let same = repo(&[
        (
            "REQ-001.md",
            doc("REQ-001", "Req", &[("mitigates", "NOTE-001")], ""),
        ),
        ("NOTE-001.md", doc("NOTE-001", "Note", &[], "")),
    ]);
    let single = Spec::from_members(vec![member(&same, Some("o/a"))]).expect("corpus");
    let within = validate(&single, &registry(), &[&same]);
    let mismatches = found(&within, "target-kind-mismatch");
    assert_eq!(mismatches.len(), 1, "{mismatches:?}");
    assert!(!mismatches[0].message.contains("o/a:"));
}

#[trace("FR-085-AC-7")]
#[test]
fn an_unconstrained_to_has_no_kind_mismatch_and_the_finding_is_tunable() {
    // The same module plus a relation whose `to` is empty.
    let module = TempDir::new().expect("module dir");
    let manifest = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/cross-repo/manifest.yaml"),
    )
    .expect("manifest");
    fs::write(
        module.path().join("manifest.yaml"),
        format!(
            "{manifest}  - name: req-cites\n    from: Req\n    edges: [cites]\n    to: []\n    \
             direction: outgoing\n    check: req-no-cite\n"
        ),
    )
    .expect("write module");
    let open = Registry::load_module(module.path()).expect("module loads");
    let a = repo(&[
        (
            "REQ-001.md",
            doc("REQ-001", "Req", &[("cites", "NOTE-001")], ""),
        ),
        ("NOTE-001.md", doc("NOTE-001", "Note", &[], "")),
    ]);
    let single = Spec::from_members(vec![member(&a, Some("o/a"))]).expect("corpus");
    let report = validate(&single, &open, &[&a]);
    assert!(found(&report, "target-kind-mismatch").is_empty());
    let unmet: Vec<_> = found(&report, "req-no-cite");
    assert!(unmet.is_empty(), "the edge satisfies `to: []`: {unmet:?}");

    // Advisory by default, promotable through the FR-057 key.
    let (x, y) = two_repo_fixture();
    let both = corpus(&[(&x, "o/a"), (&y, "o/b")]);
    let default = validate(&both, &registry(), &[&x, &y]);
    assert!(default
        .errors
        .iter()
        .all(|f| f.reason != "target-kind-mismatch"));
    assert_eq!(
        default
            .warnings
            .iter()
            .filter(|f| f.reason == "target-kind-mismatch")
            .count(),
        1
    );

    let mut map = GrammarSeverityMap::new();
    map.insert(
        "trace:target-kind-mismatch".into(),
        GrammarSeverityLevel::Error,
    );
    let promoted = validate(&both, &registry().with_grammar_severity(map), &[&x, &y]);
    assert_eq!(
        promoted
            .errors
            .iter()
            .filter(|f| f.reason == "target-kind-mismatch")
            .count(),
        1
    );

    let mut map = GrammarSeverityMap::new();
    map.insert(
        "trace:target-kind-mismatch".into(),
        GrammarSeverityLevel::Off,
    );
    let off = validate(&both, &registry().with_grammar_severity(map), &[&x, &y]);
    assert!(found(&off, "target-kind-mismatch").is_empty());
}

#[trace("FR-085-AC-8")]
#[test]
fn bare_ids_and_relative_links_resolve_only_within_the_sources_member() {
    // Both repositories live under one parent, so `../../b/spec/HAZ-001.md`
    // from o/a names a file that exists: a single corpus-wide path index
    // would resolve it.
    let parent = TempDir::new().expect("parent");
    let write_repo = |name: &str, files: &[(&str, String)]| {
        for (rel, text) in files {
            let path = parent.path().join(name).join("spec").join(rel);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, text).expect("write");
        }
        CorpusMember {
            identity: Some(format!("o/{name}")),
            load: quire_rs::corpus::walk::load_repo(&parent.path().join(name).join("spec")),
        }
    };
    let a = write_repo(
        "a",
        &[
            (
                "REQ-001.md",
                doc(
                    "REQ-001",
                    "Req",
                    &[("mitigates", "HAZ-001")],
                    "see [other repo](../../b/spec/HAZ-001.md) and [local](./REQ-002.md)",
                ),
            ),
            ("REQ-002.md", doc("REQ-002", "Req", &[], "")),
        ],
    );
    let b = write_repo("b", &[("HAZ-001.md", doc("HAZ-001", "Haz", &[], ""))]);
    assert!(parent.path().join("b/spec/HAZ-001.md").exists());
    let corpus = Spec::from_members(vec![a, b]).expect("corpus");
    let out = corpus.outgoing("REQ-001");

    let bare = out
        .iter()
        .find(|e| e.edge_type == "mitigates")
        .expect("bare");
    assert_eq!(
        bare.resolution,
        Resolution::Dangling,
        "o/a holds no HAZ-001"
    );
    let by_link = |target: &str| {
        out.iter()
            .find(|e| e.edge_type == "references" && e.target.ends_with(target))
            .unwrap_or_else(|| panic!("{target}: {out:?}"))
            .resolution
    };
    assert_eq!(by_link("REQ-002"), Resolution::Resolved);
    assert_eq!(by_link("HAZ-001.md"), Resolution::Dangling);
}

#[trace("FR-085-AC-9")]
#[test]
fn two_members_declaring_one_identity_build_no_corpus() {
    let (a, b) = two_repo_fixture();
    let err = Spec::from_members(vec![member(&a, Some("o/x")), member(&b, Some("o/x"))])
        .expect_err("duplicate identity");
    assert_eq!(
        err,
        CorpusError::DuplicateIdentity {
            identity: "o/x".into()
        }
    );
    assert!(err.to_string().contains("o/x"));
}

#[trace("FR-085-AC-10")]
#[test]
fn an_identity_less_single_member_corpus_resolves_lexically() {
    let a = repo(&[
        (
            "REQ-001.md",
            doc(
                "REQ-001",
                "Req",
                &[("mitigates", "ix://anyone/anything/spec/HAZ-001")],
                "",
            ),
        ),
        ("HAZ-001.md", doc("HAZ-001", "Haz", &[], "")),
    ]);
    let spec = Spec::from_members(vec![member(&a, None)]).expect("one member needs no identity");
    let out = spec.outgoing("REQ-001");
    assert!(out.iter().all(|e| e.resolution == Resolution::Resolved));
    assert!(spec
        .referencing("HAZ-001")
        .iter()
        .any(|e| e.edge_type == "mitigates"));
}

#[trace("FR-085-AC-11")]
#[test]
fn classification_is_independent_of_member_order_and_reads_nothing_after_build() {
    let (a, b) = two_repo_fixture();
    let classify = |spec: &Spec| {
        let mut rows: Vec<(String, String, String, bool)> = spec
            .edges()
            .iter()
            .map(|e| {
                (
                    e.source_repo.clone().unwrap_or_default(),
                    e.source.clone(),
                    e.target.clone(),
                    e.resolution == Resolution::Resolved,
                )
            })
            .collect();
        rows.sort();
        rows
    };
    let ab = corpus(&[(&a, "o/a"), (&b, "o/b")]);
    let ba = corpus(&[(&b, "o/b"), (&a, "o/a")]);
    // `edges()` of an unscoped corpus is the whole set in either order.
    assert_eq!(classify(&ab), classify(&ba));
    // Edges compare on what they say, not on the slots their corpus gave them.
    assert!(ab.edges().iter().all(|e| ba.edges().contains(e)));
    assert_eq!(
        classify(&ab),
        classify(&corpus(&[(&a, "o/a"), (&b, "o/b")]))
    );

    // No filesystem read after construction.
    drop((a, b));
    assert!(ab
        .outgoing("REQ-001")
        .iter()
        .all(|e| e.resolution == Resolution::Resolved));
    assert!(ab.by_qualified_id("o/b", "HAZ-001").is_some());
}

#[trace("FR-085-AC-12")]
#[test]
fn one_corpus_yields_each_of_the_three_outcomes_and_no_other() {
    let (a, b) = two_repo_fixture();
    let report = validate(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry(), &[&a, &b]);

    let mut summary: Vec<(String, String)> = report
        .errors
        .iter()
        .chain(&report.warnings)
        .map(|f| {
            let subject = [
                "REQ-001", "REQ-002", "REQ-003", "HAZ-001", "NOTE-001", "HAZ-404",
            ]
            .into_iter()
            .find(|id| f.message.contains(&format!("'{id}'")) || f.message.contains(id))
            .unwrap_or("?");
            (f.reason.to_string(), subject.to_string())
        })
        .collect();
    summary.sort();
    assert_eq!(
        summary,
        vec![
            // One typed frontmatter edge and its unsatisfied relation.
            // The URI in the frontmatter is outside the Markdown body.
            ("dangling-reference".to_string(), "HAZ-404".to_string()),
            ("req-no-haz".to_string(), "REQ-002".to_string()),
            // The wrong-kind edge cannot satisfy the relation either.
            ("req-no-haz".to_string(), "REQ-003".to_string()),
            ("target-kind-mismatch".to_string(), "REQ-003".to_string()),
            // the satisfied edge produces nothing: no REQ-001 or HAZ-001 row
        ]
    );
    let dangling = found(&report, "dangling-reference");
    assert_eq!(dangling[0].path, a.path().join("spec/REQ-002.md"));
    assert!(dangling[0].message.contains("edge 'mitigates'"));
}

#[trace("FR-085-AC-13")]
#[test]
fn a_multi_member_corpus_requires_every_identity() {
    let (a, b) = two_repo_fixture();
    let err = Spec::from_members(vec![member(&a, Some("o/a")), member(&b, None)])
        .expect_err("missing identity");
    assert_eq!(err, CorpusError::MissingIdentity { member: 1 });
    let both = Spec::from_members(vec![member(&a, None), member(&b, None)]).expect_err("both");
    assert_eq!(both, CorpusError::MissingIdentity { member: 0 });
}

#[trace("FR-085-AC-14")]
#[test]
fn a_single_member_with_identity_resolves_only_its_own_authority() {
    let a = repo(&[
        (
            "REQ-001.md",
            doc(
                "REQ-001",
                "Req",
                &[
                    ("mitigates", "ix://o/a/spec/HAZ-001"),
                    ("cites", "ix://o/b/spec/HAZ-001"),
                ],
                "",
            ),
        ),
        ("HAZ-001.md", doc("HAZ-001", "Haz", &[], "")),
    ]);
    let spec = Spec::from_members(vec![member(&a, Some("o/a"))]).expect("corpus");
    let out = spec.outgoing("REQ-001");
    let of = |verb: &str| {
        out.iter()
            .find(|e| e.edge_type == verb)
            .expect(verb)
            .resolution
    };
    assert_eq!(of("mitigates"), Resolution::Resolved);
    assert_eq!(of("cites"), Resolution::Dangling);
}

#[trace("FR-085-AC-15", "FR-027-AC-10", "FR-025-AC-3")]
#[test]
fn an_id_held_by_two_members_is_not_a_duplicate_and_by_id_does_not_pick() {
    let a = repo(&[
        ("X.md", doc("X", "Req", &[], "")),
        ("Y.md", doc("Y", "Req", &[("cites", "X")], "")),
    ]);
    let b = repo(&[
        ("X.md", doc("X", "Haz", &[], "")),
        ("Z.md", doc("Z", "Haz", &[], "")),
    ]);
    let spec = corpus(&[(&a, "o/a"), (&b, "o/b")]);

    assert!(!spec
        .diagnostics()
        .iter()
        .any(|d| matches!(d, Diagnostic::DuplicateArtifactId { .. })));
    assert!(spec.by_id("X").is_none(), "ambiguous id answers nothing");
    assert!(
        spec.by_id("Z").is_some(),
        "an id held by one member answers"
    );
    let in_a = spec.by_qualified_id("o/a", "X").expect("o/a X");
    let in_b = spec.by_qualified_id("O/B", "X").expect("o/b X");
    assert_eq!(in_a.concept_type(), Some("Req"));
    assert_eq!(in_b.concept_type(), Some("Haz"));
    assert!(spec.by_qualified_id("o/c", "X").is_none());

    // A bare `X` in o/a resolves to o/a's X.
    let edge = &spec.edges().iter().find(|e| e.source == "Y").expect("edge");
    assert_eq!(edge.target_repo.as_deref(), Some("o/a"));

    // Within one member a repeated id is still a duplicate.
    let dup = repo(&[
        ("p/X.md", doc("X", "Req", &[], "")),
        ("q/X.md", doc("X", "Req", &[], "")),
    ]);
    let single = Spec::from_members(vec![member(&dup, Some("o/d"))]).expect("corpus");
    assert_eq!(
        single
            .diagnostics()
            .iter()
            .filter(|d| matches!(d, Diagnostic::DuplicateArtifactId { .. }))
            .count(),
        1
    );
}

#[trace("FR-085-AC-16")]
#[test]
fn validate_corpus_resolves_edges_across_members() {
    let (a, b) = two_repo_fixture();
    let registry = registry();
    let refs = |report: &BundleReport| -> Vec<String> {
        found(report, "dangling-reference")
            .iter()
            .map(|f| f.message.clone())
            .collect()
    };
    let with_b = refs(&validate(
        &corpus(&[(&a, "o/a"), (&b, "o/b")]),
        &registry,
        &[&a, &b],
    ));
    assert!(!with_b.iter().any(|m| m.contains("HAZ-001")), "{with_b:?}");
    assert!(!with_b.iter().any(|m| m.contains("NOTE-001")), "{with_b:?}");

    // o/b loaded but no longer holding the hazard: the miss is dangling.
    let b_without = repo(&[("NOTE-001.md", doc("NOTE-001", "Note", &[], ""))]);
    let without_hazard = refs(&validate(
        &corpus(&[(&a, "o/a"), (&b_without, "o/b")]),
        &registry,
        &[&a, &b_without],
    ));
    assert!(
        without_hazard.iter().any(|m| m.contains("HAZ-001")),
        "{without_hazard:?}"
    );
}

#[trace("FR-085-AC-17")]
#[test]
fn a_miss_in_a_loaded_member_is_dangling_but_an_unloaded_authority_is_not() {
    let a = repo(&[(
        "REQ-001.md",
        doc(
            "REQ-001",
            "Req",
            &[],
            "[in b](ix://o/b/spec/HAZ-404) and [elsewhere](ix://o/c/spec/HAZ-405)",
        ),
    )]);
    let b = repo(&[("HAZ-001.md", doc("HAZ-001", "Haz", &[], ""))]);
    let report = validate(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry(), &[&a, &b]);
    let messages: Vec<&str> = found(&report, "dangling-reference")
        .iter()
        .map(|f| f.message.as_str())
        .collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("HAZ-404"));
}

#[trace("FR-085-AC-18")]
#[test]
fn identity_matching_folds_ascii_case() {
    let (a, b) = two_repo_fixture();
    // `ix://o/b/...` resolves to the member declared `O/B`.
    let spec = corpus(&[(&a, "o/a"), (&b, "O/B")]);
    let edge = spec
        .outgoing("REQ-001")
        .into_iter()
        .find(|e| e.edge_type == "mitigates")
        .expect("edge");
    assert_eq!(edge.resolution, Resolution::Resolved);
    assert_eq!(edge.target_repo.as_deref(), Some("O/B"));

    let err = Spec::from_members(vec![member(&a, Some("o/b")), member(&b, Some("O/B"))])
        .expect_err("case-only difference is a duplicate");
    assert!(matches!(err, CorpusError::DuplicateIdentity { .. }));
}

#[trace("FR-085-AC-19")]
#[test]
fn every_finding_names_the_member_of_its_source_document() {
    let (a, b) = two_repo_fixture();
    let report = validate(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry(), &[&a, &b]);
    for reason in ["req-no-haz", "target-kind-mismatch", "dangling-reference"] {
        let hits = found(&report, reason);
        assert!(!hits.is_empty(), "{reason}");
        assert!(
            hits.iter().all(|f| f.repo.as_deref() == Some("o/a")),
            "{reason}: {hits:?}"
        );
    }

    // A hazard finding is attributed to o/b.
    let lonely = repo(&[("HAZ-009.md", doc("HAZ-009", "Haz", &[], ""))]);
    let report = validate(
        &corpus(&[(&a, "o/a"), (&lonely, "o/l")]),
        &registry(),
        &[&a, &lonely],
    );
    let hazard = found(&report, "unmitigated-haz");
    assert_eq!(hazard.len(), 1);
    assert_eq!(hazard[0].repo.as_deref(), Some("o/l"));

    // A member with no identity carries none.
    let single = Spec::from_members(vec![member(&lonely, None)]).expect("corpus");
    let report = validate(&single, &registry(), &[&lonely]);
    let hazard = found(&report, "unmitigated-haz");
    assert_eq!(hazard.len(), 1);
    assert_eq!(hazard[0].repo, None);
}

#[trace("FR-085-AC-20")]
#[test]
fn a_single_identity_less_member_validates_as_validate_bundle_does() {
    let (a, _b) = two_repo_fixture();
    let registry = registry();
    let single = Spec::from_members(vec![member(&a, None)]).expect("corpus");
    let via_corpus = validate(&single, &registry, &[&a]);
    let via_bundle = validate_bundle(
        &single,
        &registry,
        BundlePosture::Okf,
        &a.path().join("spec"),
        a.path(),
    );
    assert_eq!(via_corpus, via_bundle);
    assert!(
        !via_bundle.warnings.is_empty(),
        "the comparison is not vacuous"
    );
}

#[trace("FR-085-AC-21")]
#[test]
fn model_paths_resolve_against_each_members_own_reference_root() {
    // Both members keep an unmitigated requirement under `spec/fixtures/`,
    // which the model excludes by a path relative to the member's repository
    // root. Each member's own root excludes its own copy.
    let fixture = || {
        repo(&[
            ("fixtures/REQ-900.md", doc("REQ-900", "Req", &[], "")),
            (
                "REQ-001.md",
                doc("REQ-001", "Req", &[("cites", "REQ-900")], ""),
            ),
        ])
    };
    let (a, b) = (fixture(), fixture());
    let spec = corpus(&[(&a, "o/a"), (&b, "o/b")]);
    let registry = registry();

    let own = validate(&spec, &registry, &[&a, &b]);
    let unmet = found(&own, "req-no-haz");
    assert!(
        !unmet.iter().any(|f| f.message.contains("REQ-900")),
        "{unmet:?}"
    );
    assert_eq!(unmet.len(), 2, "REQ-001 in each member: {unmet:?}");

    // Control: a member handed another member's root does not borrow the
    // exclusion, so its own fixture is reported.
    let pairs = [
        (a.path().join("spec"), a.path().to_path_buf()),
        (b.path().join("spec"), a.path().to_path_buf()),
    ];
    let refs: Vec<(&Path, &Path)> = pairs
        .iter()
        .map(|(d, r)| (d.as_path(), r.as_path()))
        .collect();
    let crossed = validate_corpus(&spec, &registry, BundlePosture::Okf, &refs).expect("validates");
    let crossed_unmet = found(&crossed, "req-no-haz");
    assert!(
        crossed_unmet.iter().any(|f| f.message.contains("REQ-900")),
        "{crossed_unmet:?}"
    );
}

#[trace("FR-085-AC-22")]
#[test]
fn a_corpus_needs_members_root_pairs_and_a_fixed_identity() {
    assert_eq!(
        Spec::from_members(vec![]).expect_err("none"),
        CorpusError::NoMembers
    );

    let (a, b) = two_repo_fixture();
    let spec = corpus(&[(&a, "o/a"), (&b, "o/b")]);
    let only = (a.path().join("spec"), a.path().to_path_buf());
    let err = validate_corpus(
        &spec,
        &registry(),
        BundlePosture::Okf,
        &[(only.0.as_path(), only.1.as_path())],
    )
    .expect_err("one pair for two members");
    assert_eq!(
        err,
        CorpusError::RootCount {
            members: 2,
            roots: 1
        }
    );
    assert!(err.to_string().contains('2') && err.to_string().contains('1'));

    let err = spec
        .with_bundle_package("o/z")
        .map(|_| ())
        .expect_err("fixed");
    assert_eq!(err, CorpusError::IdentityFixed { members: 2 });
}

#[trace("FR-085-AC-23")]
#[test]
fn members_report_their_count_and_declared_identity() {
    let (a, b) = two_repo_fixture();
    let spec = corpus(&[(&a, "o/a"), (&b, "O/B")]);
    assert_eq!(spec.member_count(), 2);
    assert_eq!(spec.member_identity(0), Some("o/a"));
    assert_eq!(spec.member_identity(1), Some("O/B"));
    assert_eq!(spec.member_identity(2), None);
    let bare = Spec::from_members(vec![member(&a, None)]).expect("corpus");
    assert_eq!(bare.member_count(), 1);
    assert_eq!(bare.member_identity(0), None);
}

#[trace("FR-085-AC-24")]
#[test]
fn load_warnings_belong_to_their_member_whatever_the_root_spelling() {
    let note = |name: &str| (name.to_string(), "plain text, no frontmatter\n".to_string());
    let a = repo(&[("REQ-001.md", doc("REQ-001", "Req", &[], ""))]);
    let b = repo(&[("HAZ-001.md", doc("HAZ-001", "Haz", &[], ""))]);
    for (dir, name) in [(&a, "a-notes.md"), (&b, "b-notes.md")] {
        let (rel, text) = note(name);
        fs::write(dir.path().join("spec").join(rel), text).expect("write");
    }
    let spec = corpus(&[(&a, "o/a"), (&b, "o/b")]);
    // Roots spelled with `..`, which a lexical prefix test against the loaded
    // paths would not match.
    let spelled: Vec<(PathBuf, PathBuf)> = [&a, &b]
        .iter()
        .map(|d| {
            (
                d.path().join("spec").join("..").join("spec"),
                d.path().to_path_buf(),
            )
        })
        .collect();
    let refs: Vec<(&Path, &Path)> = spelled
        .iter()
        .map(|(d, r)| (d.as_path(), r.as_path()))
        .collect();
    let report = validate_corpus(&spec, &registry(), BundlePosture::Okf, &refs).expect("validates");
    let warned: Vec<(String, Option<String>)> = found(&report, "no-frontmatter")
        .iter()
        .map(|f| {
            (
                f.path
                    .file_name()
                    .expect("name")
                    .to_string_lossy()
                    .into_owned(),
                f.repo.clone(),
            )
        })
        .collect();
    assert_eq!(
        warned,
        vec![
            ("a-notes.md".to_string(), Some("o/a".to_string())),
            ("b-notes.md".to_string(), Some("o/b".to_string())),
        ]
    );
}

#[trace("FR-085-AC-25")]
#[test]
fn a_wrong_kind_source_on_an_incoming_relation_leaves_it_unsatisfied_without_a_mismatch() {
    // A Note mitigates the hazard; the relation wants a Req.
    let a = repo(&[(
        "NOTE-001.md",
        doc(
            "NOTE-001",
            "Note",
            &[("mitigates", "ix://o/b/spec/HAZ-001")],
            "",
        ),
    )]);
    let b = repo(&[("HAZ-001.md", doc("HAZ-001", "Haz", &[], ""))]);
    let report = validate(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry(), &[&a, &b]);
    assert!(found(&report, "target-kind-mismatch").is_empty());
    let unmet = found(&report, "unmitigated-haz");
    assert_eq!(unmet.len(), 1, "{unmet:?}");
    assert_eq!(unmet[0].repo.as_deref(), Some("o/b"));
}

#[test]
fn the_assurance_export_refuses_a_multi_member_corpus() {
    use quire_rs::symbols::trace::SymbolGraph;
    use quire_rs::symbols::SymbolExtraction;
    use quire_rs::{build_assurance_export, AssuranceError, AssuranceInput};

    let (a, b) = two_repo_fixture();
    let spec = corpus(&[(&a, "o/a"), (&b, "o/b")]);
    let registry = registry();
    let err = build_assurance_export(AssuranceInput {
        spec: &spec,
        registry: &registry,
        corpus_root: a.path(),
        symbols: &SymbolExtraction::default(),
        symbol_graph: &SymbolGraph::default(),
    })
    .expect_err("several members");
    assert_eq!(err, AssuranceError::MultiMemberCorpus { members: 2 });
}

#[test]
fn an_id_shared_by_two_members_is_still_checked_in_each() {
    let a = repo(&[("X.md", doc("X", "Req", &[], ""))]);
    let b = repo(&[("X.md", doc("X", "Req", &[], ""))]);
    let spec = corpus(&[(&a, "o/a"), (&b, "o/b")]);
    // The whole-corpus entry point walks every member's documents.
    let report = validate_bundle(
        &spec,
        &registry(),
        BundlePosture::Okf,
        &a.path().join("spec"),
        a.path(),
    );
    assert_eq!(found(&report, "req-no-haz").len(), 2);
}

/// A document whose `## Relationships` table holds `(name, verb, target)`
/// rows, read by the semantic layer rather than as a frontmatter edge.
fn typed(id: &str, object: &str, rows: &[(&str, &str, &str)]) -> String {
    let mut text = format!(
        "---\nid: {id}\ntype: {object}\nobject: {object}\ntitle: {id}\n---\n\n# {id}\n\n\
         ## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n"
    );
    for (name, verb, target) in rows {
        text.push_str(&format!("| {name} | {verb} | {target} | 0..1 |\n"));
    }
    text
}

fn semantic_registry() -> Registry {
    let registry = Registry::load_module(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/traceability/cross-repo-semantic"),
    )
    .expect("fixture module loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

fn semantic_findings(report: &BundleReport) -> Vec<String> {
    report
        .errors
        .iter()
        .chain(&report.warnings)
        .map(|f| f.message.clone())
        .filter(|m| m.contains("semantic"))
        .collect()
}

/// Typed rows are read only under the strict posture, as `validate --okf
/// --strict` runs it.
fn validate_strict(corpus: &Spec, registry: &Registry, dirs: &[&TempDir]) -> BundleReport {
    let pairs = roots(dirs);
    let refs: Vec<(&Path, &Path)> = pairs
        .iter()
        .map(|(d, r)| (d.as_path(), r.as_path()))
        .collect();
    validate_corpus(corpus, registry, BundlePosture::Strict, &refs).expect("validates")
}

/// The staff repository `o/b` holds the top unit and a person; the
/// leadership repository `o/a` holds a unit whose parent row is `target`.
fn semantic_pair(target: &str) -> (TempDir, TempDir) {
    let a = repo(&[(
        "child.md",
        typed("child", "unit", &[("parent", "parent_unit", target)]),
    )]);
    let b = repo(&[
        ("top.md", typed("top", "unit", &[])),
        ("pat.md", typed("pat", "person", &[])),
    ]);
    (a, b)
}

#[trace("FR-085-AC-26")]
#[test]
fn a_relationship_row_into_another_member_resolves_without_a_module_import() {
    let registry = semantic_registry();
    let (a, b) = semantic_pair("ix://o/b/top");
    let both = corpus(&[(&a, "o/a"), (&b, "o/b")]);
    let report = validate_strict(&both, &registry, &[&a, &b]);
    assert_eq!(semantic_findings(&report), Vec::<String>::new());

    // The same row with the member absent names no loaded repository, so it
    // is still refused as before.
    let alone = corpus(&[(&a, "o/a")]);
    let report = validate_strict(&alone, &registry, &[&a]);
    let findings = semantic_findings(&report);
    assert!(
        findings
            .iter()
            .any(|m| m.contains("target-not-id") || m.contains("is not a bundle artifact id")),
        "{findings:?}"
    );
}

#[trace("FR-085-AC-27")]
#[test]
fn a_relationship_row_into_another_member_is_checked_against_what_it_holds() {
    let registry = semantic_registry();

    // An id the member does not hold is refused at the row.
    let (a, b) = semantic_pair("ix://o/b/nowhere");
    let report = validate_strict(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry, &[&a, &b]);
    let findings = semantic_findings(&report);
    assert!(
        findings
            .iter()
            .any(|m| m.contains("ix://o/b/nowhere") && m.contains("is not a bundle artifact id")),
        "{findings:?}"
    );

    // A target of a kind outside the verb's allowed links is a kind mismatch.
    let (a, b) = semantic_pair("ix://o/b/pat");
    let report = validate_strict(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry, &[&a, &b]);
    let findings = semantic_findings(&report);
    assert!(
        findings
            .iter()
            .any(|m| m.contains("ix://o/b/pat") && m.contains("satisfies no allowed_links")),
        "{findings:?}"
    );

    // Member identities compare ASCII case-insensitively (FR-085-AC-18).
    let (a, b) = semantic_pair("ix://O/B/top");
    let report = validate_strict(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry, &[&a, &b]);
    assert_eq!(semantic_findings(&report), Vec::<String>::new());
}

fn acyclic_rows_registry() -> Registry {
    let registry = Registry::load_module(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/traceability/acyclic-rows"),
    )
    .expect("fixture module loads");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    registry
}

fn unit(id: &str, parent: Option<&str>) -> String {
    let rows: Vec<(&str, &str, &str)> = parent
        .map(|target| ("parent", "parent_unit", target))
        .into_iter()
        .collect();
    typed(id, "unit", &rows)
}

#[trace("FR-058-AC-53")]
#[test]
fn a_loop_of_relationship_rows_over_an_acyclic_verb_is_one_cycle() {
    let registry = acyclic_rows_registry();

    // Three units whose parent rows close a loop inside one repository.
    let a = repo(&[
        ("eng.md", unit("eng", Some("ix://o/a/platform"))),
        ("platform.md", unit("platform", Some("ix://o/a/infra"))),
        ("infra.md", unit("infra", Some("ix://o/a/eng"))),
    ]);
    let report = validate_strict(&corpus(&[(&a, "o/a")]), &registry, &[&a]);
    let hits = found(&report, "cyclic-parent_unit");
    assert_eq!(hits.len(), 1, "a three-row loop is one finding: {hits:?}");
    for id in ["eng", "platform", "infra"] {
        assert!(hits[0].message.contains(id), "path names {id}: {hits:?}");
    }
    // Rows are read in every posture, not only under `--strict`.
    let pairs = roots(&[&a]);
    let refs: Vec<(&Path, &Path)> = pairs
        .iter()
        .map(|(d, r)| (d.as_path(), r.as_path()))
        .collect();
    let okf = validate_corpus(
        &corpus(&[(&a, "o/a")]),
        &registry,
        BundlePosture::Okf,
        &refs,
    )
    .expect("validates");
    assert_eq!(found(&okf, "cyclic-parent_unit").len(), 1);

    // A frontmatter edge and a row over the verb are one graph.
    let mixed_eng = unit("eng", None).replacen(
        "title: eng\n",
        "title: eng\nrelationships:\n  - target: \"ix://o/a/platform\"\n    type: \"parent_unit\"\n",
        1,
    );
    let mixed = repo(&[
        ("eng.md", mixed_eng),
        ("platform.md", unit("platform", Some("ix://o/a/eng"))),
    ]);
    let report = validate_strict(&corpus(&[(&mixed, "o/a")]), &registry, &[&mixed]);
    assert_eq!(
        found(&report, "cyclic-parent_unit").len(),
        1,
        "a frontmatter edge closed by a row: {:?}",
        found(&report, "cyclic-parent_unit")
    );

    // The same units as a tree are not a cycle.
    let tree = repo(&[
        ("eng.md", unit("eng", None)),
        ("platform.md", unit("platform", Some("ix://o/a/eng"))),
        ("infra.md", unit("infra", Some("ix://o/a/eng"))),
    ]);
    let report = validate_strict(&corpus(&[(&tree, "o/a")]), &registry, &[&tree]);
    assert!(found(&report, "cyclic-parent_unit").is_empty());

    // A row whose target does not resolve leaves the corpus and closes nothing.
    let dangling = repo(&[
        ("eng.md", unit("eng", Some("ix://o/a/platform"))),
        ("platform.md", unit("platform", Some("ix://o/a/nowhere"))),
    ]);
    let report = validate_strict(&corpus(&[(&dangling, "o/a")]), &registry, &[&dangling]);
    assert!(found(&report, "cyclic-parent_unit").is_empty());
}

#[trace("FR-058-AC-53")]
#[test]
fn a_loop_of_relationship_rows_through_two_members_is_one_cycle() {
    let registry = acyclic_rows_registry();
    let a = repo(&[("child.md", unit("child", Some("ix://o/b/top")))]);
    let b = repo(&[("top.md", unit("top", Some("ix://o/a/child")))]);
    let report = validate_strict(&corpus(&[(&a, "o/a"), (&b, "o/b")]), &registry, &[&a, &b]);
    let hits = found(&report, "cyclic-parent_unit");
    assert_eq!(hits.len(), 1, "a loop through two members: {hits:?}");
    assert!(
        hits[0].message.contains("o/a:child") && hits[0].message.contains("o/b:top"),
        "{hits:?}"
    );
}

#[trace("FR-085-AC-29")]
#[test]
fn a_members_semantic_index_names_itself_and_lists_the_other_members() {
    let (a, b) = two_repo_fixture();
    let corpus = corpus(&[(&a, "o/a"), (&b, "o/b")]);
    let index = corpus
        .member_semantic_index(0, &registry())
        .expect("member 0 is loaded");

    assert_eq!(index.package, "o/a");
    let own: Vec<&str> = index.artifacts.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(own, ["REQ-001", "REQ-002", "REQ-003"]);
    assert_eq!(index.corpus_members, ["o/b"]);
    let imported: Vec<(&str, &str, Option<&str>)> = index
        .imported_artifacts
        .iter()
        .map(|x| (x.package.as_str(), x.id.as_str(), x.object.as_deref()))
        .collect();
    assert_eq!(
        imported,
        [
            ("o/b", "HAZ-001", Some("Haz")),
            ("o/b", "NOTE-001", Some("Note")),
        ]
    );
    assert!(corpus.member_semantic_index(2, &registry()).is_none());
}
