//! Parse-path benches (Task 014, NFR-002).
//!
//! Measures `parse_document` on a small, a medium and a 5 MB document and
//! `validate_document` on a typical artifact. Asserts the NFR-002 medians last,
//! so a miss still leaves every measurement recorded.

use std::path::Path;
use std::time::Duration;

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use ix_trace_rs::trace;
use quire_rs::{parse_document, validate_document, Registry};

#[path = "support/median.rs"]
mod support;
use support::median;

const SMALL: &str = "## A\nfoo\n## B\nbar\n";

/// A typical authored FR artifact (< 32 KB): frontmatter + the four
/// required sections + an AC table — the NFR-002-AC-4 envelope.
const FR_ARTIFACT: &str = "---\n\
id: FR-901\n\
title: \"A conformant requirement\"\n\
type: FR\n\
---\n\
# [FR-901] A conformant requirement\n\
\n\
## Description\n\
The system SHALL preserve byte-exact content across a parse round-trip.\n\
\n\
## Specification\n\
On parse, the engine retains every byte of the section body verbatim.\n\
\n\
## Acceptance Criteria\n\
\n\
| ID | Criteria | Verification |\n\
|----|----------|--------------|\n\
| FR-901-AC-1 | Round-trip is byte-identical | Integration Test |\n\
\n\
## Dependencies\n\
\n\
- **Upstream**: none\n\
- **Downstream**: none\n";

fn build_medium() -> String {
    let mut s = String::with_capacity(64 * 1024);
    s.push_str("---\nid: bench\n---\n");
    for i in 0..200 {
        s.push_str(&format!("## Section {i}\n"));
        for _ in 0..20 {
            s.push_str("some content line that has a little weight to it.\n");
        }
    }
    s
}

/// 5 MB with about 5000 headings, the NFR-002-AC-1 document.
fn build_five_megabytes() -> String {
    const SIZE: usize = 5 << 20;
    let mut s = String::with_capacity(SIZE + 2048);
    while s.len() < SIZE {
        s.push_str("## Section\n");
        for _ in 0..21 {
            s.push_str("some content line that has a little weight to it.\n");
        }
    }
    s
}

#[trace(
    "NFR-002-AC-1",
    "NFR-002-M-1",
    "NFR-002-M-2",
    "NFR-009-AC-9",
    "NFR-009-M-1"
)]
fn bench_parse(c: &mut Criterion) {
    let medium = build_medium();
    let big = build_five_megabytes();
    let mut group = c.benchmark_group("parse");
    group.bench_function("small", |b| {
        b.iter(|| {
            let d = parse_document(black_box(SMALL));
            black_box(d);
        });
    });
    group.bench_function("medium_64kb", |b| {
        b.iter(|| {
            let d = parse_document(black_box(&medium));
            black_box(d);
        });
    });
    group.sample_size(20);
    group.bench_function("five_megabytes", |b| {
        b.iter(|| {
            let d = parse_document(black_box(&big));
            black_box(d);
        });
    });
    group.finish();

    let median = median(11, || parse_document(black_box(&big)));
    eprintln!("parse_document 5 MB median: {median:?} (< 500 ms)");
    assert!(median < Duration::from_millis(500), "median {median:?}");
}

/// `validate_document` on a typical FR-sized artifact against a **warm**
/// Registry (load cost excluded).
#[trace("NFR-002-AC-4", "NFR-002-M-3")]
fn bench_validate_document(c: &mut Criterion) {
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/modules/req-fixture");
    let registry = Registry::load_module(&module).expect("load req-fixture module");
    let arch = registry.archetype("FR").expect("FR archetype loaded");

    let mut group = c.benchmark_group("validate_document");
    group.bench_function("fr_artifact", |b| {
        b.iter(|| {
            let r = validate_document(black_box(arch), black_box(FR_ARTIFACT));
            black_box(r);
        });
    });
    group.finish();

    let median = median(101, || validate_document(arch, black_box(FR_ARTIFACT)));
    eprintln!("validate_document median: {median:?} (< 1 ms)");
    assert!(median < Duration::from_millis(1), "median {median:?}");
}

criterion_group!(benches, bench_parse, bench_validate_document);
criterion_main!(benches);
