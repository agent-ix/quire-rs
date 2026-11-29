//! Coverage reconciliation over a mixed fixture corpus.
//!
//! `tests/fixtures/coverage_baseline/` exercises the reconciliation surface at
//! once: archetype-minted ids, an auxiliary matrix, an `exclude:` glob, all
//! three status classes, the `no_source_symbol` exemption, an untracked
//! symbol, a dangling reference, an undeclared archetype and criteria
//! classification.

use std::path::{Path, PathBuf};

use quire_rs::coverage::compute;
use quire_rs::symbols::{extract_tree_excluding, trace as symbol_trace};
use quire_rs::{Registry, Spec};

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/coverage_baseline")
        .join(rel)
}

/// The fixture corpus produces each kind of finding, and the declared
/// exclusions hold on both the id and criteria axes.
#[test]
fn tc824_the_baseline_corpus_still_exercises_the_surface() {
    let scope = fixture("scope");
    let document_root = scope.join("spec");
    let registry = Registry::load_module(&fixture("module")).expect("load baseline module");
    let spec = Spec::from_path(&document_root);
    let extraction = extract_tree_excluding(&scope, &[Path::new("spec")]);
    let model = registry.traceability().cloned().unwrap_or_default();
    let graph = symbol_trace::bind(&extraction, &model);
    let report = compute(&spec, &registry, &graph, &scope).expect("model declared");

    assert!(report.totals.total > 0, "the model must mint");
    assert!(report.totals.backed > 0, "something must be backed");
    assert!(
        report.totals.backed < report.totals.total,
        "and something must not be — a fully-backed corpus exercises no gap"
    );
    assert!(!report.unbacked_rows.is_empty(), "unbacked rows");
    assert!(!report.status_lies.is_empty(), "status lies");
    assert!(
        !report.no_symbol_rows.is_empty(),
        "the no_source_symbol exemption"
    );
    assert!(
        !report.undeclared_statuses.is_empty(),
        "a status value the module's vocabulary classes as nothing (CR-083)"
    );
    assert!(
        !report.untracked_symbols.is_empty(),
        "a symbol tagged with an id nothing declares"
    );
    assert!(!report.groups.is_empty(), "per-document group counts");
    assert!(!report.criteria.is_empty(), "criteria classification");
    assert_eq!(
        report.unmatched_tags.len(),
        1,
        "the baseline must gate the row-addressable unmatched-tag surface"
    );
    // "Healthy MODEL", not healthy corpus: this fixture deliberately carries
    // unbacked rows, status lies and untracked symbols, and the assertion is
    // that its module DECLARATION is sound — no unread marker form, no dead
    // declaration, no ratio over a population the binder could not read.
    //
    // `catch-all-universal` (#261) is the one diagnostic that describes
    // criterion PROSE rather than the model, so it is excluded by name and
    // everything else — including any reason added later — still fails here.
    // An allowlist would have quietly stopped gating each new check; naming the
    // single exclusion keeps the gate closed by default.
    //
    // `range-in-trace-tag` (CR-187) is a deliberate exclusion: the corpus
    // carries `covers_range`'s authored range tag — a fixture choice, not a
    // model defect.
    //
    // Direct criterion markers back their live criteria without a matrix-row
    // join, so no row-gating finding belongs in this baseline.
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.reason == "range-in-trace-tag"),
        "the corpus must produce the range-in-trace-tag finding (CR-187): {:?}",
        report.diagnostics
    );
    assert!(
        report
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.reason != "criterion-tagged-outside-row"),
        "direct criterion markers are not row-gated"
    );
    let model_health: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| {
            d.reason != "catch-all-universal"
                && d.reason != "range-in-trace-tag"
                && d.reason != "trace-id-outside-marker"
        })
        .collect();
    assert!(
        model_health.is_empty(),
        "the baseline model is healthy: {model_health:?}"
    );

    // The `exclude:` glob holds where it is declared: the fixture's colliding
    // id mints nothing and its dangling `TC-666` is never read.
    let json = report.to_json();
    assert!(
        !json.contains("TC-666"),
        "an excluded document's references reached the report"
    );
    assert!(
        !report
            .groups
            .iter()
            .any(|g| g.document.contains("fixtures/")),
        "an excluded document minted ids: {:?}",
        report.groups
    );

    // CR-060: and the model-level `exclude:` holds on the criteria
    // axis too. Until #124, the CR-028 walk had no exclusion to apply, so
    // deliberately malformed fixture data inflated the criteria denominator
    // and was body-parsed despite the declaration saying it is not corpus
    // data.
    assert!(
        !report
            .criteria
            .iter()
            .any(|c| c.document.contains("fixtures/")),
        "an excluded document contributed criteria: {:?}",
        report.criteria
    );
    assert!(
        !spec
            .by_id("FR-900")
            .expect("FR-900 is in the corpus")
            .body_is_parsed(),
        "an excluded document must not be body-parsed either"
    );
    // And the undeclared archetype was never body-parsed (CR-049).
    assert!(
        !spec
            .by_id("ADR-001")
            .expect("ADR-001 is in the corpus")
            .body_is_parsed(),
        "an undeclared archetype must not be body-parsed during coverage"
    );

    // CR-187: computed coverage statuses over `spec/FR-003.md`.
    // Its direct criterion tags have no corresponding TC rows, so criterion
    // status comes from the markers themselves.
    use quire_rs::coverage::CoverageMatrixStatus;
    let status = |id: &str| {
        report
            .coverage_matrix
            .iter()
            .flat_map(|r| &r.criteria)
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no coverage_matrix criterion {id}"))
            .status
    };
    assert_eq!(status("FR-003-AC-1"), CoverageMatrixStatus::Tagged);
    assert_eq!(status("FR-003-AC-2"), CoverageMatrixStatus::Untagged);
    assert_eq!(
        status("FR-003-AC-3"),
        CoverageMatrixStatus::TaggedByIgnoredTest
    );
    assert_eq!(
        status("FR-003-AC-4"),
        CoverageMatrixStatus::MethodWithoutSymbol
    );
}
