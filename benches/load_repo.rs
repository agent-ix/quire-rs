//! TC-455 / NFR-015: `load_repo` throughput on a synthetic corpus,
//! measured at 1 and 8 threads. Asserts the walk medians and that the parse
//! fan-out scales with cores (parallel efficiency of the full parse).
//!
//! Since CR-047 the walk parses headers only, so `load_repo_1k` measures
//! the header-tier walk; `load_repo_1k_bodies` additionally forces every
//! lazy body so NFR-015's full-parse scaling claim stays evidenced.
//!
//! Run: `cargo bench --bench load_repo`. The thread count is set via a
//! scoped rayon pool so a single process can measure both.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use criterion::{criterion_group, criterion_main, Criterion};
use ix_trace_rs::trace;
use quire_rs::{load_repo, RepoLoad};
use rayon::prelude::*;
use rayon::ThreadPool;

const DOC_COUNT: usize = 1_000;
const MEDIAN_SAMPLES: usize = 11;

fn synthetic_corpus() -> PathBuf {
    let mut root = std::env::temp_dir();
    root.push(format!("quire_bench_load_repo_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    for i in 0..DOC_COUNT {
        let body = format!(
            "---\nid: FR-{i:04}\ntype: FR\nuuid: 0190b6a0-0000-7000-8000-{i:012}\n---\n\
             # Behavior\n\nSome representative requirement prose for document {i}.\n\n\
             ## Acceptance\n\n- **FR-{i:04}-AC-1**: a representative criterion.\n\
             - **FR-{i:04}-AC-2**: another one with a bit more text to parse.\n\n\
             ## Notes\n\nTrailing section with a fenced block:\n\n```rust\nfn x() {{}}\n```\n"
        );
        fs::write(root.join(format!("FR-{i:04}.md")), body).unwrap();
    }
    root
}

/// The header-tier walk.
fn walk(root: &Path) -> RepoLoad {
    let load = load_repo(root);
    assert_eq!(load.documents.len(), DOC_COUNT);
    load
}

/// The walk with every lazy body forced: the full parse.
fn walk_bodies(root: &Path) -> RepoLoad {
    let load = walk(root);
    load.documents.par_iter().for_each(|d| {
        d.body();
    });
    load
}

/// Median wall time of `run` on `pool`. Dropping the result is not timed.
fn median(pool: &ThreadPool, run: impl Fn() -> RepoLoad + Sync) -> Duration {
    let mut samples: Vec<Duration> = (0..MEDIAN_SAMPLES)
        .map(|_| {
            let start = Instant::now();
            let load = pool.install(&run);
            let elapsed = start.elapsed();
            drop(load);
            elapsed
        })
        .collect();
    samples.sort_unstable();
    samples[MEDIAN_SAMPLES / 2]
}

#[trace("FR-024-AC-8", "NFR-015-AC-1", "NFR-015-AC-2")]
fn bench_load_repo(c: &mut Criterion) {
    let root = synthetic_corpus();

    let pools = [1usize, 8usize].map(|threads| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
    });
    let [walk_1, walk_8] = pools.each_ref().map(|pool| median(pool, || walk(&root)));
    let speedup = walk_1.as_secs_f64() / walk_8.as_secs_f64();
    eprintln!(
        "load_repo {DOC_COUNT}-document median speedup: 1-thread={walk_1:?}, 8-thread={walk_8:?}, \
         ratio={speedup:.3}x"
    );
    let [full_1, full_8] = pools
        .each_ref()
        .map(|pool| median(pool, || walk_bodies(&root)));
    let efficiency = full_1.as_secs_f64() / (8.0 * full_8.as_secs_f64());
    eprintln!(
        "load_repo with bodies median: 1-thread={full_1:?}, 8-thread={full_8:?}, \
         parallel efficiency={efficiency:.3}"
    );

    // Header-tier walk only (the CR-047 lazy-body default).
    let mut group = c.benchmark_group("load_repo_1k");
    for (threads, pool) in [1usize, 8usize].into_iter().zip(&pools) {
        group.bench_function(format!("threads_{threads}"), |b| {
            b.iter(|| pool.install(|| walk(&root)));
        });
    }
    group.finish();

    // Walk + every body forced (the pre-CR-047 full-parse quantity).
    let mut group = c.benchmark_group("load_repo_1k_bodies");
    for (threads, pool) in [1usize, 8usize].into_iter().zip(&pools) {
        group.bench_function(format!("threads_{threads}"), |b| {
            b.iter(|| pool.install(|| walk_bodies(&root)));
        });
    }
    group.finish();

    let _ = fs::remove_dir_all(&root);

    // Asserted last so a miss still leaves every measurement recorded.
    assert!(
        walk_1 < Duration::from_millis(600),
        "1-thread median {walk_1:?}"
    );
    assert!(
        walk_8 < Duration::from_millis(200),
        "8-thread median {walk_8:?}"
    );
    assert!(
        efficiency >= 0.6,
        "parallel efficiency {efficiency:.3} is below 0.6 (1-thread={full_1:?}, 8-thread={full_8:?})"
    );
}

criterion_group!(benches, bench_load_repo);
criterion_main!(benches);
