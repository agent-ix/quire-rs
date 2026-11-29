---
id: NFR-003
title: "Zero unsafe Blocks in v1"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-004"
    type: "traces_to"
    cardinality: "1:1"
---

## Statement

`quire-rs` SHALL contain zero first-party `unsafe` blocks in v1.

If a future release introduces an `unsafe` block (e.g. for FFI), the addition requires:

1. A `// SAFETY: <reason>` comment justifying memory invariants.
2. A code review with explicit acknowledgment of the unsafe addition.
3. An ADR in `spec/assets/adr/` recording why the unsafe was needed.

> **CR (2026-06, ADR 0006):** the zero-`unsafe` invariant is a **compile-time
> guarantee**. The crate root carries
> `#![cfg_attr(not(feature = "python"), forbid(unsafe_code))]`, so any first-party
> `unsafe` in the default build is a hard **compile error**. The forbid is scoped
> off for `--features python` (PyO3 macros expand to `unsafe` in-crate); that build
> is checked by inspection (AC-4). This supersedes the
> scheduled Miri job ([NFR-012](./NFR-012-miri-ub-check.md), retired): with zero first-party `unsafe` enforced at
> compile time, there is no first-party UB surface for Miri to interpret; dependency
> advisories are covered by `cargo-audit` ([NFR-014](./NFR-014-advisory-checking.md)) and the concurrency surface by
> `loom` ([NFR-017](./NFR-017-concurrency-permutation.md)).

## Rationale

Inheriting from `agent-ix/ecaz` ([StR-004](../stakeholder/StR-004-safety-scaffolding-inheritance.md)), unsafe code is the highest-risk surface in a Rust crate. A markdown parser + templating engine has no legitimate need for unsafe in v1 — every operation can be expressed in safe Rust with negligible performance penalty.

### Scope: the `python` feature (v0.3)

The PyO3 binding ([FR-023](../functional/FR-023-python-binding-surface.md)) is feature-gated. PyO3's `#[pyclass]`/`#[pymethods]`/`#[pymodule]` macros expand to `unsafe` internally, but that unsafe is **upstream** (in the `pyo3` crate), not first-party `quire-rs` source. The zero-unsafe invariant therefore SHALL hold for **first-party source under all feature combinations**, including `--features python`: `quire-rs`'s own `src/python/` module SHALL contain no hand-written `unsafe` blocks. If a PyO3 pattern genuinely requires a first-party `unsafe` block, it follows the same three-step process above (SAFETY comment + review + ADR).

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-003-AC-1 | RETIRED: A script check for `// SAFETY:` comments; AC-5 enforces the zero-unsafe invariant at compile time. | Withdrawn |
| NFR-003-AC-2 | RETIRED: An empty baseline file for the AC-1 script. | Withdrawn |
| NFR-003-AC-3 | A grep `rg 'unsafe\s*\{' src/` returns zero matches. | Inspection |
| NFR-003-AC-4 | `rg 'unsafe\s*\{' src/` returns zero matches **with the `python` feature enabled** (first-party binding source is unsafe-free; PyO3 macro-generated unsafe is upstream and not counted). | Inspection |
| NFR-003-AC-5 | The crate root declares `#![cfg_attr(not(feature = "python"), forbid(unsafe_code))]`; the **default** `cargo build` compiles (the compiler proves zero first-party `unsafe`), and introducing any first-party `unsafe` block/fn/`impl` makes the default build **fail to compile**. `cargo build --features python` compiles with the forbid scoped off. | Demonstration |

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| First-party `unsafe` blocks in `src/` (default build) | 0 | 0 | static-quality (`rg 'unsafe\s*\{' src/`) |
| First-party `unsafe` blocks with `--features python` | 0 | 0 | static-quality |
| Default build compiles under `#![forbid(unsafe_code)]` | Pass | Pass | compile-time-check |

## Verification

- The default build compiles under the crate-root `forbid(unsafe_code)` (AC-5).
- The `python` feature build is checked by searching `src/` for `unsafe` blocks (AC-4).
