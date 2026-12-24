---
id: NFR-015
title: "Repository Walk Throughput Scales With Cores"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-011"
    type: "traces_to"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-024"
    type: "depends_on"
    cardinality: "1:1"
---

## Statement

`RepoLoad::load_repo` over a corpus of **1,000 markdown documents** (representative spec-artifact sizes, ~2–20 KB each) SHALL complete in:

- **p50 < 600 ms** single-threaded, and
- **p50 < 200 ms** on 8 threads,

on the canonical baseline runner (Apple Silicon M2 Pro, release build). The bench reports the speedup of the parse fan-out ([FR-024](../functional/FR-024-parallel-repo-walk.md)) and the parallel efficiency; no floor is set on them.

> **CR note (2026-12-23, PLAT-2660):** an efficiency floor of 0.6 was stated and
> never asserted. The measure includes the serial directory walk and needs about
> eight physical cores; with the assertion it read 0.207 to 0.299 on a loaded
> seven-core host (quire-rs#804). It is now a reported figure.

### Cross-runner policy

Per-runner baselines stored separately (Apple Silicon M2 Pro canonical; Ubuntu x86_64 CI allowance +50%). Same regression-gate policy as [NFR-002](./NFR-002-parse-latency.md).

## Rationale

`filament_parser` loads whole spec repos; the per-file Python path is sequential and GIL-bound. The entire point of pushing the walk into Rust ([StR-005](../stakeholder/StR-005-native-python-bindings.md), [US-011](../usecase/US-011-python-parses-repo-via-bindings.md)) is to recover the parallelism the GIL denied. The 8-thread target is the gate; the reported efficiency shows how much of it comes from scaling.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-015-AC-1 | `benches/load_repo.rs` loads a synthetic 1,000-document corpus and asserts the `load_repo` medians at 1 and 8 threads are below 600 ms and 200 ms respectively. | Analysis |
| NFR-015-AC-2 | The bench prints the two walk medians, the speedup `T1 / T8` and the parallel efficiency `T1 / (8 × T8)`. It asserts no floor on them. | Analysis |
| NFR-015-AC-3 | `make perf-check` compares both thread counts against the stored baseline and fails on a slowdown above the runner's allowance (>10% on the canonical Apple Silicon runner, >50% on Ubuntu). | Demonstration |
| NFR-015-AC-4 | A correctness assertion on the same corpus confirms `documents.len() == 1000` and the output ordering is path-sorted and identical across both thread counts (ties [FR-024-AC-4](../functional/FR-024-parallel-repo-walk.md) / [NFR-006](./NFR-006-determinism.md) to the throughput bench). | Test |

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| `load_repo` p50, 1,000-doc corpus, single-threaded (canonical M2 Pro) | < 600 ms | 600 ms | performance-benchmarking (Criterion) |
| `load_repo` p50, 1,000-doc corpus, 8 threads | < 200 ms | 200 ms | performance-benchmarking (Criterion) |
| Parallel efficiency `T1 / (8 × T8)` | reported | none | performance-benchmarking (Criterion) |
| Same-runner regression vs stored baseline (either thread count) | no slowdown | < 10% canonical; < 50% Ubuntu CI | performance-benchmarking (Criterion) |
| Output correctness: `documents.len()` and path-sorted ordering across thread counts | 1000, identical | 1000, identical | Inspection (correctness assertion) |

## Verification

- Criterion benches in `benches/load_repo.rs`, run on demand with `make perf-check` against a stored baseline; no pull request or schedule starts them. Thread count is set via rayon pool configuration in the bench harness.
