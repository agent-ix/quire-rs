---
id: NFR-019
title: "Input Robustness: No Panic on Arbitrary Input"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-032"
    type: "depends_on"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-011"
    type: "depends_on"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-027"
    type: "depends_on"
    cardinality: "1:1"
---

## Statement

The retained query/validate/extract surfaces — `parse_document`,
`validate_document`, `extract`, and the whole-spec query API ([FR-027](../functional/FR-027-whole-spec-query-api.md)) — SHALL
**never panic** on arbitrary input. Given any `&str` (including non-UTF-8-adjacent
byte sequences passed as lossy text, truncated frontmatter, unbalanced fences,
megabyte-scale degenerate input, or adversarial Unicode) the engine SHALL return a
typed `Result`/`ValidationResult` or a well-formed (possibly empty) value — never
unwind via `panic!`, `unwrap`, `expect`, slice-index out of bounds, or arithmetic
overflow.

The same holds for source files: `extract_file` with every language adapter and the
trace binder ([FR-051](../functional/FR-051-source-symbol-extraction.md)) SHALL return an
extraction or a diagnostic for any source text, whatever its syntax or nesting.

This is the engine-wide expression of the §11 failure model ("the library SHALL NOT
panic on malformed input") for the post-render surface. Property tests check it on
every run of the test suite; fuzzing checks it when a person runs `make fuzz`.

## Rationale

`quire-rs` is consumed in-process through the PyO3 bindings ([FR-023](../functional/FR-023-python-binding-surface.md)) by long-lived
services (filament-core, analysis workers). A panic there aborts the host process or
poisons the GIL. The render path that previously carried template-error panics is
gone; the remaining surfaces take **untrusted document text** directly and must
degrade to typed errors, not crashes.

## Acceptance Criteria

> **CR note (2026-12-22, PLAT-2598):** source files are named beside documents
> (AC-3). The texts no longer say that fuzzing runs before a release or that the
> property test runs on every pull request: no step starts the first, and the
> hosted test workflow starts by hand only.

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-019-AC-1 | A `cargo-fuzz` target feeds arbitrary byte slices (as lossy `&str`) into `parse_document`, `validate_document`, and `extract` and runs clean (no panic) for 60 seconds under `make fuzz`; any discovered crash is committed as a regression reproducer (parity with [NFR-011-AC-4](./NFR-011-fuzz-testing.md)). | Test |
| NFR-019-AC-2 | A proptest generates random strings (including empty, fence-only, frontmatter-only, and deeply nested heading inputs) and asserts `parse_document`, `validate_document`, and `extract` each return a value or typed error without panicking across all generated cases. | Test |
| NFR-019-AC-3 | A `cargo-fuzz` target feeds arbitrary text to `extract_file` for every source language with an adapter, binds trace markers on the result, and runs clean (no panic) for 60 seconds under `make fuzz`. | Test |

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| Panics / UB from `parse_document`/`validate_document`/`extract` on arbitrary bytes | 0 | 0 | fuzzing (cargo-fuzz, on demand) |
| property-based-testing (proptest) cases returning value-or-typed-error without panic | 100% | 100% | property-based-testing (proptest, `PROPTEST_CASES=512`) |
| Discovered crash committed as regression reproducer | Pass | Pass | Inspection |

## Verification

- Fuzz targets under `fuzz/fuzz_targets/`, run on demand with `make fuzz` ([NFR-011](./NFR-011-fuzz-testing.md)).
- Proptest in `tests/it/robustness.rs`, part of `make test`.
