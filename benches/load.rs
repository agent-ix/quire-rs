//! Loader benches (Task 014, NFR-007).
//!
//! Measures cold-start `Registry::load_from` against a synthetic module corpus
//! generated before timing starts.

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use ix_trace_rs::trace;
use quire_rs::Registry;

#[path = "support/load_corpus.rs"]
mod load_corpus;

#[trace("FR-013-AC-4", "NFR-007-AC-1")]
fn bench_registry_load(c: &mut Criterion) {
    let corpus = tempfile::tempdir().expect("corpus directory");
    load_corpus::generate(corpus.path());
    let mut group = c.benchmark_group("load");
    group.bench_function("registry_load_from_synthetic_corpus", |b| {
        b.iter(|| {
            let r = Registry::load_from(&[black_box(corpus.path())]).expect("load");
            black_box(r);
        });
    });
    group.finish();
}

criterion_group!(benches, bench_registry_load);
criterion_main!(benches);
