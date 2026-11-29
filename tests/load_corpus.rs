use std::path::Path;

use ix_trace_rs::trace;
use quire_rs::Registry;

#[trace("FR-013-AC-4", "NFR-007-AC-1")]
#[test]
fn load_bench_corpus_loads_every_declared_type_cleanly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/modules/load-corpus");
    let registry = Registry::load_from(&[root.as_path()]).expect("load the bench corpus");

    // A bench over a corpus that partly failed to load would time less work.
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    assert!(
        registry.diagnostics().is_empty(),
        "{:?}",
        registry.diagnostics()
    );
    let mut names: Vec<_> = registry.archetype_names().collect();
    names.sort_unstable();
    assert_eq!(names, ["Book", "Loan", "Member", "Shelf", "call-number"]);
}
