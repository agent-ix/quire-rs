---
id: NFR-007
title: "Archetype Load Cost Amortized Across Calls"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-013"
    type: "depends_on"
    cardinality: "1:1"
---

## Statement

Archetype compilation (JSON Schema → validator) SHALL happen at `Registry::load_from(...)` time. Per-call operations (`validate_document`, `apply_patch`, `extract`) SHALL NOT re-read disk. `validate_document` against a loaded archetype SHALL return the same result after the module's source directory has been moved away.

Targets:

- **Load cost (cold)**: `Registry::load_from(...)` of a corpus of 28 artifact types and 87 object types in 5 modules completes in **under 100 ms median** on the canonical baseline runner (Apple Silicon M2 Pro). Ubuntu x86_64 CI allowance: +50% (< 150 ms).
- **Per-extract cost (warm)**: After load, `extract` median against a 32 KB document is under 5 ms for typical multi-yield DSLs.

## Rationale

The engine must be cheap to use in hot paths (Filament editor live-preview, bulk batch jobs). Up-front compilation is the standard pattern for high-perf validation engines; the cost is paid once per process and amortized over many calls. Per-call disk I/O or schema re-parsing would defeat the entire perf model.

## Change Records

> **CR (2026-11-29):** The load targets and AC-1 name a synthetic corpus the
> bench generates, in place of manifests and schemas copied from other
> repositories. The Statement's no-recompile clause is replaced by the
> behaviour `tests/it/no_hidden_recompile.rs` shows.

> **CR note (2026-12-22, PLAT-2753, PLAT-2598):** the text said that the benches
> run on every pull request. No step starts them: they run with
> `make perf-check`, or when a person dispatches `ci.yml`.

## Acceptance Criteria

> **CR note (2026-11-26):** The render and template runtime was removed with
> NFR-001's render path. NFR-007-AC-3 and AC-4 have no operation to instrument
> or soak in this repository; their method is `Withdrawn` (PLAT-2059).

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-007-AC-1 | A criterion bench `bench_registry_load` measures cold load of the synthetic corpus of `benches/support/load_corpus.rs` (28 artifact types and 87 object types in 5 modules) and reports median under 100 ms. | Analysis |
| NFR-007-AC-2 | RETIRED: A criterion bench `bench_render_after_load` measures 10000 sequential renders against a pre-loaded registry and reports per-call median under 1 ms with no I/O or compile events captured. | Withdrawn |
| NFR-007-AC-3 | RETIRED: A test instrumented via `tracing` asserts zero `Template::parse` and zero `JSONSchema::compile` calls during a `render` operation. | Withdrawn |
| NFR-007-AC-4 | RETIRED: Holding a `Registry` reference across many `render` calls produces no monotonically growing memory footprint (verified by a long-running soak test). | Withdrawn |

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| `Registry::load_from` cold load, synthetic corpus (canonical M2 Pro) | < 100 ms median | 100 ms median | performance-benchmarking (Criterion) |
| Cold load on Ubuntu x86_64 CI runner | within +50% of canonical | < 150 ms median | performance-benchmarking (Criterion) |
| Warm per-extract latency (32 KB doc) | < 5 ms median | 5 ms median | performance-benchmarking (Criterion) |
| RETIRED: Archetype schema compiles during `validate_document` / `apply_patch`, counted by instrumentation that does not exist | 0 | 0 | Withdrawn |

## Verification

- Criterion benches in `benches/load.rs`, run on demand with `make perf-check` against stored baselines.
- `tests/it/no_hidden_recompile.rs` validates after the module source is moved away, so `validate_document` reads no schema file per call.
