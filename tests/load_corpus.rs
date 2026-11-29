use ix_trace_rs::trace;
use quire_rs::Registry;

#[path = "../benches/support/load_corpus.rs"]
mod load_corpus;

#[trace("FR-013-AC-4")]
#[test]
fn load_bench_corpus_loads_every_declared_type_cleanly() {
    let corpus = tempfile::tempdir().expect("corpus directory");
    load_corpus::generate(corpus.path());
    let registry = Registry::load_from(&[corpus.path()]).expect("load the bench corpus");

    // A bench over a corpus that partly failed to load would time less work.
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());
    assert!(
        registry.diagnostics().is_empty(),
        "{:?}",
        registry.diagnostics()
    );
    assert_eq!(
        registry.archetype_names().count(),
        load_corpus::ARTIFACT_TYPES + load_corpus::OBJECT_TYPES
    );
}
