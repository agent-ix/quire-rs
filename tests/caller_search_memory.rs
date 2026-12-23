//! FR-099-AC-22: caller search needs memory in proportion to the source.
//!
//! A program of its own, because it counts what the process allocates.
#![cfg(feature = "rust-symbols")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use ix_trace_rs::trace;
use quire_rs::impact::{analyze, FileChange, ImpactInput, LineRange, SourceSnapshot};
use quire_rs::traceability::TraceabilityModel;

/// The system allocator, with the bytes in use, their maximum, and the sum of all
/// bytes ever asked for.
struct Counting;

static IN_USE: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to the system allocator with the arguments it came with.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let in_use = IN_USE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        MOST.fetch_max(in_use, Ordering::Relaxed);
        ASKED.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller upholds the contract of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        IN_USE.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `block` came from `alloc` above with the same layout.
        unsafe { System.dealloc(block, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// What a caller search of `changed` in `source` needs.
struct Need {
    /// The most bytes in use at once, and the sum of all bytes asked for.
    most: usize,
    asked: usize,
    /// The unresolved calls with their line.
    unresolved: Vec<(usize, String)>,
}

fn search(source: &str) -> Need {
    let snapshot = |revision: &str, source: &str| SourceSnapshot {
        revision: revision.into(),
        files: BTreeMap::from([("src/lib.rs".into(), source.into())]),
    };
    let (base, head) = (snapshot("base", ""), snapshot("head", source));
    let before = IN_USE.load(Ordering::Relaxed);
    let asked = ASKED.load(Ordering::Relaxed);
    MOST.store(before, Ordering::Relaxed);
    let report = analyze(ImpactInput {
        base: Some(&base),
        head: Some(&head),
        changes: &[FileChange {
            path: "src/lib.rs".into(),
            base: None,
            head: Some(LineRange { start: 1, end: 1 }),
        }],
        traceability: &TraceabilityModel::default(),
        available_spec_ids: &BTreeSet::new(),
        unavailable_spec_ids: &BTreeSet::new(),
        caller_search_depth: Some(1),
    })
    .expect("a report");
    let most = MOST.load(Ordering::Relaxed) - before;
    let asked = ASKED.load(Ordering::Relaxed) - asked;
    assert_eq!(report.caller_searches.len(), 1);
    let unresolved = report.caller_searches[0].unresolved_calls.iter();
    Need {
        most,
        asked,
        unresolved: unresolved
            .map(|call| (call.line, call.callee.clone()))
            .collect(),
    }
}

/// One test, so that nothing else allocates in the meantime. Four hundred bytes for
/// each byte of source are more than syntax trees and symbols need; the square of the
/// length is a multiple of that in every case here.
#[trace("FR-099-AC-22", "FR-051-AC-75")]
#[test]
fn caller_search_needs_memory_in_proportion_to_the_source() {
    const FACTOR: usize = 400;
    const KEPT: usize = 1 << 20;

    // The type arguments of each callee hold the next one.
    let callees = format!(
        "fn f() {{}}\nfn g() {{\n{}1{};\n}}\n",
        "A::<{".repeat(15_000),
        "}>::f()".repeat(15_000)
    );
    let need = search(&callees);
    let limit = callees.len() * FACTOR + 2 * KEPT;
    assert!(need.most < limit, "generic callees: {} bytes", need.most);
    assert!(need.unresolved.iter().all(|(line, _)| *line == 3));
    let listed: BTreeSet<&str> = need.unresolved.iter().map(|call| call.1.as_str()).collect();
    assert!(listed.contains("A::<{1}>::f") && listed.contains("...f"));
    let kept: usize = listed.iter().map(|callee| callee.len()).sum();
    assert!(kept > KEPT / 2 && kept < KEPT + 100, "{kept} bytes");

    // Each callee of a chain holds the calls before it.
    let chain = format!("fn f() {{}}\nfn g() {{\na{};\n}}\n", ".f()".repeat(20_000));
    let need = search(&chain);
    let limit = chain.len() * FACTOR + 2 * KEPT;
    assert!(need.most < limit, "a chain: {} bytes", need.most);

    // Each call can mean a function of every module around it. The names of the
    // modules around the caller are 3,000 bytes, and nothing may copy them for
    // each call and module. What the rest of the analysis asks for with each line is
    // taken out by a source of the same lines without a call.
    let modules = |line: &str| {
        let (open, close) = ("mod a {\n".repeat(1_000), "}\n".repeat(1_000));
        let lines = line.repeat(500);
        search(&format!(
            "fn b() {{}}\nmod c {{\n{open}fn f() {{\n{lines}}}\n{close}}}\n"
        ))
    };
    let (calls, others) = (modules("b();\n"), modules("b  ;\n"));
    let asked = calls.asked.saturating_sub(others.asked);
    assert!(asked < 500 * 40_000, "500 calls asked for {asked} bytes");
}
