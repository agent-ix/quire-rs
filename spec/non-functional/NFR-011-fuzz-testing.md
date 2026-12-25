---
id: NFR-011
title: "Fuzz Testing on Untrusted-Input Surfaces"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-005"
    type: "traces_to"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-002"
    type: "traces_to"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-011"
    type: "traces_to"
    cardinality: "1:1"
---

## Statement

`quire-rs` SHALL ship `cargo-fuzz` targets for each surface that consumes untrusted input. Fuzz targets run on a nightly toolchain, on demand, and look for panics, inputs over the time or memory limit, and answers that break the property their target states.

### Required fuzz targets

| Target | Surface | Crash criteria |
|---|---|---|
| `fuzz_parse_document` | `parse_document(input: &str)` ([FR-005](../functional/FR-005-parse-document-api.md)) | any panic, the input not kept verbatim, headings and section contents that do not rebuild the body ([FR-008](../functional/FR-008-byte-exact-slicing.md)) |
| `fuzz_extract_frontmatter` | `extract_frontmatter(input: &str)` ([FR-006](../functional/FR-006-frontmatter-with-fallback.md)) | any panic, a fenced block and body that together are not the input, a mapping that is not what the block says |
| `fuzz_apply_patch` | `apply_patch(archetype, current, patch)` ([FR-002](../functional/FR-002-schema-validation-pipeline.md)) | any panic on arbitrary JSON values, an accepted patch whose value the schema refuses |
| `fuzz_extract_dsl` | `extract(doc, dsl)` ([FR-011](../functional/FR-011-body-extraction-dsl.md)) | any panic, runaway record emission |
| `fuzz_load_manifest` | Manifest YAML parsing inside [FR-013](../functional/FR-013-archetype-loader.md) | any panic on arbitrary YAML |
| `fuzz_load_schema` | JSON Schema loading inside [FR-013](../functional/FR-013-archetype-loader.md) | any panic on arbitrary JSON Schema documents |
| `fuzz_load_repo` | Corpus construction and queries over adversarial document content ([FR-025](../functional/FR-025-spec-corpus-model.md)) | any panic |
| `fuzz_resolution` | Intra-spec reference resolution ([FR-026](../functional/FR-026-intra-spec-reference-resolution.md)) | any panic |
| `fuzz_validate_extract_query` | Parse, validate, extract and query surfaces ([NFR-019](./NFR-019-input-robustness.md)) | any panic |
| `fuzz_assurance_export` | Assurance export reader | any panic, an accepted export changing on round-trip |
| `fuzz_evidence_record` | Retained evidence record deserialization | any panic, an accepted record changing on round-trip |
| `fuzz_trace_trailers` | `Implements:` trailer binding in the Rust symbol adapter | any panic, a malformed id segment, an answer that changes on repetition |
| `fuzz_extract_symbols` | Source files through every language adapter and the trace binder ([FR-051](../functional/FR-051-source-symbol-extraction.md)) | any panic, a file neither recorded nor named by a diagnostic, a symbol outside the file, an id that is not in the file, a production symbol that verifies, a test that implements, an answer that changes on repetition |
| `fuzz_coverage` | One requirement document and one Rust file through coverage and the strict decision ([FR-050](../functional/FR-050-declarative-coverage-computation.md)) | any panic, totals that are not the count of the minted targets, a target backed without a verifying symbol, a strict verdict that does not follow from the report |
| `fuzz_semantic` | Semantic extraction of fields, clauses, operations and the model ([FR-069](../functional/FR-069-semantic-module-contract-at-load.md)) | any panic, a diagnostic outside the document, an answer that changes on repetition |
| `fuzz_path_query` | Path-query request, address and timestamp readers ([FR-103](../functional/FR-103-versioned-path-queries.md)) | any panic, an accepted address or time that does not read back as itself |
| `fuzz_lean_manifest` | Lean binding export reader ([FR-094](../functional/FR-094-formalizes-relation.md)) | any panic, an accepted manifest of another revision or with a path outside the repository |
| `fuzz_writeback` | Section and block edits ([FR-022](../functional/FR-022-writeback-primitives.md)) | any panic, a changed byte outside the edited section, a rewrite with the same content that changes the document, a written document that reads back differently |
| `fuzz_traceability_model` | A module's `traceability:` declaration, read, validated and bound with | any panic, a production symbol that verifies, an id that is not in the source |

### Operational policy

- Fuzz targets live under `fuzz/fuzz_targets/`.
- `make fuzz` runs every target that `cargo fuzz list` names for 60 seconds on the local host. No gate, schedule or release step starts it, so a release is no evidence that fuzzing ran.
- `.github/workflows/fuzz.yml` runs the targets of its own matrix for 5 minutes each. It starts only when a person dispatches it.
- Every run, local or hosted, passes `-timeout=5 -malloc_limit_mb=100`: an input that takes longer than 5 seconds and a single allocation above 100 MB are failures.
- A target with a structured input format keeps at least one healthy input under `fuzz/corpus/<target>/`, so a campaign starts from an accepted input.
- A run that is cited as evidence is recorded in [INS-001](../evidence/inspections.md) with the targets, the date and time, the commit and the result.
- A discovered crash MUST be filed as an issue with the reproducer corpus.
- Fuzzing is NOT a pre-merge gate (too slow); discovered crashes are P0 bugs to fix.

## Rationale

Parser, schema loader, and DSL evaluator all consume input that may be hostile or malformed. Property tests ([NFR-006](./NFR-006-determinism.md) / proptest) provide some coverage but are bounded by their generators; coverage-guided fuzzing explores edge cases proptest will not.

## Acceptance Criteria

> **CR note (2026-11-26):** AC-2's 60-second smoke run executes fuzz targets
> with cargo-fuzz; its verification method is fuzzing, matching the measurement
> table and `make fuzz` runner.

> **CR note (2026-12-22, PLAT-2539, PLAT-2598):** seven targets are added and
> each row names the property it checks. The rule that fuzzing runs before each
> release is removed: nothing enforced it, and the last five hosted runs failed.

> **CR note (2026-12-24, PLAT-2598):** AC-2 and the crash metric no longer name
> the canonical baseline runner: whether a target crashes is not a timing
> measurement.

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-011-AC-1 | `fuzz/fuzz_targets/` contains the targets listed above, each built by `cargo +nightly fuzz`. | Inspection |
| NFR-011-AC-2 | Each target runs cleanly for 60 seconds without producing a crash. | Fuzzing (`cargo-fuzz`) |
| NFR-011-AC-3 | `make fuzz` takes its targets from `cargo fuzz list`, runs each for 60 seconds, and fails when a target fails or none is listed. | Demonstration |
| NFR-011-AC-4 | A documented crash reproducer (when discovered) is committed under `fuzz/corpus/<target>/` with a regression test under `tests/regression/`. | Demonstration |
| NFR-011-AC-5 | `.github/workflows/fuzz.yml` starts by manual dispatch only, and its matrix names the targets listed above. | Inspection |

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| Listed `cargo-fuzz` targets that are absent or do not build | 0 | 0 | Inspection (`fuzz/fuzz_targets/`) |
| Crashes per target in 60s smoke run | 0 | 0 | fuzzing (cargo-fuzz) |
| Discovered crash committed as reproducer + regression test | Pass | Pass | Inspection |

## Verification

- `make fuzz`, on demand: each fuzz target in sequence for 60 seconds.
