---
id: NFR-002
title: "Parse Latency: 5 MB Document Under 500 ms"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-002"
    type: "traces_to"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-005"
    type: "depends_on"
    cardinality: "1:1"
---

## Statement

`quire_rs::parse_document(markdown)` SHALL parse a 5 MB markdown document in under **500 ms median** on the canonical baseline runner (Apple Silicon M2 Pro, release build).

For smaller documents the target is sublinear in input size up to the headings count — empirically O(n) in lines + O(n) in heading positions, no quadratic component.

### Cross-runner policy

Per-runner baselines stored separately (Apple Silicon M2 Pro canonical; Ubuntu x86_64 CI allowance +50%). A slowdown of more than 10% against the same-runner stored baseline fails the regression gate.

## Rationale

Bulk extraction across the `spec-objects-business` corpus may parse thousands of documents in a single batch. A 5 MB ceiling captures the largest realistic spec/document size; 500 ms is the upper bound at which interactive paths (editor first-paint, live preview) remain responsive.

## Acceptance Criteria

> **CR note (2026-12-22, PLAT-2753, PLAT-2598):** the texts said that the
> benches run on every pull request. No step starts them: they run with
> `make perf-check`, or when a person dispatches `ci.yml`.

> **CR note (2026-12-23, PLAT-2753):** the dispatched job saved a new baseline
> whenever one was missing, so nothing was compared and nothing failed. It now
> saves one only when asked.

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-002-AC-1 | The criterion benchmark `parse/five_megabytes` parses a synthetic 5 MB document (~5000 headings) and asserts a median below 500 ms. | Analysis |
| NFR-002-AC-2 | `make perf-check` compares against a stored baseline and fails on a slowdown above 10%, and fails when a bench has no stored baseline. The perf job of `ci.yml` compares the same way, against the newest stored baseline. Dispatched with `seed_baseline` it restores none, skips the comparison and saves its measurements as the newest baseline; no other run saves one. | Test |
| NFR-002-AC-3 | A correctness test on the same 5 MB document asserts the document round-trips: reconstructing the body from sections + preamble reproduces the input byte-for-byte (verifies [FR-008](../functional/FR-008-byte-exact-slicing.md) at scale). | Test |
| NFR-002-AC-4 | A criterion benchmark `bench_validate_document` validates a typical authored artifact (under 32 KB, FR-sized: frontmatter + required sections + an AC table) against its archetype via `validate_document`; it asserts a median below **1 ms** (warm `Registry`) and is compared with a stored baseline as in NFR-002-AC-2. | Analysis |

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| `parse_document` latency for 5 MB doc (canonical M2 Pro) | < 500 ms median | 500 ms median | performance-benchmarking (Criterion) |
| Parse latency on Ubuntu x86_64 CI runner | within +50% of canonical | < 750 ms median | performance-benchmarking (Criterion) |
| `validate_document` latency for typical artifact (< 32 KB, warm Registry) | < 1 ms median | 1 ms median | performance-benchmarking (Criterion) |
| Same-runner regression vs stored baseline | no slowdown | < 10% slowdown | performance-benchmarking (Criterion) |

## Verification

- Criterion benches in `benches/parse.rs`, run on demand with `make perf-check` against a stored baseline.
