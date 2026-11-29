---
id: NFR-001
title: "Render Latency: Sub-Millisecond Per Archetype"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-004"
    type: "traces_to"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-001"
    type: "depends_on"
    cardinality: "1:1"
---

> **RETIRED (render removal — 2026-06-04):** The render/templating feature is
> **removed** from `quire-rs` (no backward-compatibility layer). This NFR (render
> latency, sub-millisecond per archetype) is **retired** along with the render path
> ([FR-001](../functional/FR-001-render-dispatch.md)) and its user story ([US-004](../usecase/US-004-filament-editor-rerender.md)). The perf gate (G3 / task 014) now covers
> parse / validate / `validate_document` / extract latency only — see [NFR-002](./NFR-002-parse-latency.md)
> (parse) and [NFR-002-AC-4](./NFR-002-parse-latency.md) (`validate_document`). This document is kept for history
> and traceability only; its acceptance criteria are dropped from the
> required-coverage tally. The retirement is recorded in `spec.md` §2bis.

## Statement

RETIRED: `quire-rs` has no render path, so this requirement imposes no latency obligation.

## Rationale

The Filament editor ([US-004](../usecase/US-004-filament-editor-rerender.md)) re-renders on every accepted patch. To stay below a frame budget (16 ms) with room for spare, the render alone must be well under a millisecond. Sub-ms also makes bulk re-rendering of hundreds of artifacts tractable for batch jobs.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-001-AC-1 | RETIRED: A criterion benchmark `bench_render_fr` measures `render("fr", baseline_value)` and reports median below 1 ms. | Withdrawn |
| NFR-001-AC-2 | RETIRED: A criterion benchmark for each of the 10 archetypes reports median below 1 ms. | Withdrawn |
| NFR-001-AC-3 | RETIRED: A regression test compares the latest measurement against a stored baseline; a >10% slowdown fails CI. | Withdrawn |

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| RETIRED: `render(archetype, data)` latency (typical artifact, canonical M2 Pro) | < 1 ms median | 1 ms median | Withdrawn |
| RETIRED: Render latency on Ubuntu x86_64 CI runner | within +50% of canonical | < 1.5 ms median | Withdrawn |
| RETIRED: Same-runner regression vs stored baseline | no slowdown | < 10% slowdown | Withdrawn |

## Verification

None. The requirement is retired and has nothing to verify.
