// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-051-AC-75: the time to read a file is proportional to its length, however
//! deep its constructs nest.
//!
//! A tree-sitter node finds its parent and siblings from the root of the tree, so to
//! climb from one declaration costs the square of its depth. Twenty times the levels
//! take about twenty times as long; four hundred times when the square returns.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use ix_trace_rs::trace;
use quire_rs::impact::{analyze, FileChange, ImpactInput, LineRange, SourceSnapshot};
use quire_rs::symbols::{extract_file, language_of};
use quire_rs::traceability::TraceabilityModel;

/// A file, what opens once per level, what stands below all levels, what closes once
/// per level.
type Form = [&'static str; 4];

const FORMS: &[Form] = &[
    #[cfg(feature = "c-symbols")]
    [
        "deep.c",
        "#if A\n",
        "int below(void) { return 1; }\n",
        "#endif\n",
    ],
    #[cfg(feature = "cpp-symbols")]
    [
        "deep.cpp",
        "namespace {\n",
        "template <class T> int below() { return 1; }\n",
        "}\n",
    ],
    #[cfg(feature = "rust-symbols")]
    [
        "deep.rs",
        "const _: () = {\n",
        "#[test]\nfn below() { below(); }\n",
        "};\n",
    ],
    #[cfg(feature = "typescript-symbols")]
    [
        "deep.ts",
        "{\n",
        "class C { @d() below() { below(); } }\n",
        "}\n",
    ],
    #[cfg(feature = "typescript-symbols")]
    ["deep.ts", "{\n", "it.skip('below', () => {});\n", "}\n"],
    #[cfg(feature = "shell-symbols")]
    ["deep.sh", "if true; then\n", "below() { true; }\n", "fi\n"],
];

fn text([_, open, below, close]: &Form, levels: usize) -> String {
    open.repeat(levels) + below + &close.repeat(levels)
}

/// Reads one file, and searches it for callers as a change to all of it.
fn read(file: &str, text: &str) {
    let language = language_of(file.as_ref()).expect("a source file");
    let extraction = extract_file(file, language, text);
    let mut symbols = extraction.symbols.iter();
    assert!(symbols.any(|symbol| symbol.qualified_name.contains("below")));
    let snapshot = |revision: &str, text: &str| SourceSnapshot {
        revision: revision.into(),
        files: BTreeMap::from([(file.into(), text.into())]),
    };
    analyze(ImpactInput {
        base: Some(&snapshot("base", "")),
        head: Some(&snapshot("head", text)),
        changes: &[FileChange {
            path: file.into(),
            base: None,
            head: Some(LineRange {
                start: 1,
                end: text.lines().count(),
            }),
        }],
        traceability: &TraceabilityModel::default(),
        available_spec_ids: &BTreeSet::new(),
        unavailable_spec_ids: &BTreeSet::new(),
        caller_search_depth: Some(1),
    })
    .expect("a report");
}

#[trace("FR-051-AC-75")]
fn bench_deep_nesting(c: &mut Criterion) {
    let mut group = c.benchmark_group("deep_nesting");
    group.sample_size(10);
    for form in FORMS {
        let [file, _, below, _] = form;
        let time = |levels: usize| {
            let text = text(form, levels);
            let once = |_| {
                let start = Instant::now();
                read(file, &text);
                start.elapsed()
            };
            (0..3).map(once).min().unwrap_or(Duration::MAX)
        };
        let (short, long) = (time(1_000), time(20_000));
        eprintln!("{file} {below:?}: 1,000 levels {short:?}, 20,000 levels {long:?}");
        assert!(
            long < short * 100,
            "{file} {below:?}: {short:?}, then {long:?}"
        );
        let text = text(form, 1_000);
        group.bench_with_input(BenchmarkId::new(*file, *below), &text, |b, text| {
            b.iter(|| read(file, text));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_deep_nesting);
criterion_main!(benches);
