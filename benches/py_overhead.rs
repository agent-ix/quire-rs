//! Compare the installed Python wheel to the in-crate Rust parser (NFR-016).

use std::hint::black_box;
use std::time::Duration;

use criterion::{criterion_group, criterion_main, Criterion};
use ix_trace_rs::trace;
use pyo3::prelude::*;
use pyo3::types::PyString;

#[path = "support/median.rs"]
mod support;
use support::median;

const SMALL: &str =
    "---\nid: FR-101\ntype: FR\n---\n\n# Example\n\n## Description\nA small requirement.\n";
const CALLS: usize = 1_001;

#[trace("NFR-016-AC-1", "NFR-016-M-1")]
fn bench_python_overhead(c: &mut Criterion) {
    assert!(SMALL.len() <= 4 * 1024);
    Python::initialize();
    Python::attach(|py| measure(c, py)).expect("the benchmark needs the installed Quire wheel");
}

fn measure(c: &mut Criterion, py: Python<'_>) -> PyResult<()> {
    let module = py.import("quire")?;
    let source = module.getattr("__file__")?.extract::<String>()?;
    let parse = module.getattr("parse_document")?;
    let input = PyString::new(py, SMALL);

    // Import, interpreter startup, and allocating the input are outside timing.
    parse.call1((&input,))?;
    black_box(quire_rs::parse_document(SMALL));
    let call_python = || parse.call1((black_box(&input),)).expect("parse_document");
    let call_rust = || quire_rs::parse_document(black_box(SMALL));
    let mut group = c.benchmark_group("py_overhead");
    group.bench_function("python", |b| b.iter(call_python));
    group.bench_function("rust", |b| b.iter(call_rust));
    group.finish();

    let python = median(CALLS, call_python);
    let rust = median(CALLS, call_rust);
    let overhead = python.saturating_sub(rust);
    println!("Loaded {source} (CPython {})", Python::version_str());
    println!("Warm parse: Python {python:?}, Rust {rust:?}, overhead {overhead:?} (< 50 µs)");
    assert!(
        overhead < Duration::from_micros(50),
        "overhead {overhead:?}"
    );
    Ok(())
}

criterion_group!(benches, bench_python_overhead);
criterion_main!(benches);
