//! Loader benches (Task 014, NFR-007).
//!
//! Measures cold-start `Registry::load_from` against a synthetic module corpus
//! generated before timing starts, and a warm `extract`. Asserts the NFR-007
//! medians last, so a miss still leaves every measurement recorded.

use std::time::Duration;

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use ix_trace_rs::trace;
use quire_rs::{extract, parse_document, ExtractionDsl, Registry};
use serde_json::json;

#[path = "support/load_corpus.rs"]
mod load_corpus;
#[path = "support/median.rs"]
mod support;
use support::median;

#[trace("FR-013-AC-4", "NFR-007-AC-1", "NFR-007-M-1", "NFR-007-M-2")]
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

    let median = median(11, || Registry::load_from(&[corpus.path()]).expect("load"));
    eprintln!("Registry::load_from median: {median:?} (< 100 ms)");
    assert!(median < Duration::from_millis(100), "median {median:?}");
}

/// A 32 KB document of forty units and a DSL that yields one record per unit.
#[trace("NFR-007-M-3")]
fn bench_extract(c: &mut Criterion) {
    const UNITS: usize = 40;
    let mut text = String::from("# Algorithms\n\n");
    for unit in 0..UNITS {
        text.push_str(&format!("## Algorithm {unit}\n\n### Purpose\n\n"));
        for _ in 0..15 {
            text.push_str("some content line that has a little weight to it.\n");
        }
        text.push('\n');
    }
    assert!(text.len() >= 30 << 10, "{} bytes", text.len());
    let document = parse_document(&text);
    let dsl: ExtractionDsl = serde_json::from_value(json!({
        "yield_pattern": {
            "iterate_over": { "section_path": ["Algorithms"], "kind": "heading" },
            "per_match": {
                "purpose": { "from": "section_body", "after_heading": "Purpose", "required": true },
            },
        },
    }))
    .expect("a multi-yield DSL");
    let run = || extract(black_box(&document), black_box(&dsl)).expect("extracts");
    assert_eq!(run().records.len(), UNITS);

    c.bench_function("extract/multi_yield_32kb", |b| b.iter(run));

    let median = median(101, run);
    eprintln!("extract 32 KB median: {median:?} (< 5 ms)");
    assert!(median < Duration::from_millis(5), "median {median:?}");
}

criterion_group!(benches, bench_registry_load, bench_extract);
criterion_main!(benches);
