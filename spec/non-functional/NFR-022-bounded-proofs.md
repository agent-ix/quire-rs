---
id: NFR-022
title: "Bounded proofs of small position and decision logic"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-007"
    type: "traces_to"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-008"
    type: "traces_to"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-022"
    type: "traces_to"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-073"
    type: "traces_to"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-103"
    type: "traces_to"
---

# NFR-022: Bounded proofs of small position and decision logic

## Statement

`quire-rs` SHALL prove, with the Kani model checker and for every input within a
stated bound, the byte and column arithmetic an edit or a section relies on, the
combination of clause outcomes, and the calendar check of a query time.

## Scope

- Applies to: small functions over bytes, counts and closed enumerations, where
  one wrong case changes the wrong bytes or turns an undecided answer into a
  decided one.
- Operational context: a local run by a person or an agent. It is no gate of a
  pull request and no hosted workflow runs it.
- Not applied to: logic over maps, long text, parsed documents or a whole
  coverage report. The state is too large for the checker; property tests, fuzz
  targets ([NFR-011](./NFR-011-fuzz-testing.md)) and enumerating tests cover it.

### Proved functions

| Function | Statement proved | Bound |
|---|---|---|
| `writeback::body_start_offset` | An edit counts its lines from the body the frontmatter reader returns ([FR-022](../functional/FR-022-writeback-primitives.md)) | ASCII text up to 12 bytes, with or without a byte order mark |
| `parser::slice` line table and section content | The content of a section is exactly the bytes between its heading line and the next heading or the end ([FR-008](../functional/FR-008-byte-exact-slicing.md)) | ASCII body up to 6 bytes, any two lines |
| `parser::walk::leading_columns` | Indentation is counted in columns, a tab to the next multiple of four ([FR-007](../functional/FR-007-fenced-block-heading-walk.md)) | ASCII line up to 6 bytes |
| `parser::walk::Fence::closes` | Only a bare run of the same mark, at least as long and indented at most three columns, closes a fence ([FR-007](../functional/FR-007-fenced-block-heading-walk.md)) | fences of 3 to 5 marks at top level, ASCII line up to 7 bytes |
| `clauses::combine_all`, `combine_any` | An unresolved term never makes a result decided ([FR-073](../functional/FR-073-generic-clause-sets.md)) | up to 3 terms |
| `path_query::UtcTime::parse` | A time is read exactly when the calendar has it ([FR-103](../functional/FR-103-versioned-path-queries.md)) | every ASCII text of 20 bytes |

## Rationale

Examples and random inputs rarely meet the one length, tab or line break at which
an offset is wrong by one. Within its bound the checker tries every input. A
proof says nothing beyond its bound, so each harness states the bound and what it
leaves out.

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| Listed functions without a passing harness | 0 | 0 | Demonstration (`make kani`) |
| Harness covers not reached | 0 | 0 | Demonstration (`make kani`) |

## Verification

`make kani` runs every harness and fails when an assertion fails, the unwinding
bound is too small, or a cover is not reached.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-022-AC-1 | Each function listed above has a Kani harness that passes for every input within the listed bound. | Test |
| NFR-022-AC-2 | Each harness has at least one `kani::cover` for the case it is about, and `make kani` fails when a cover is not reached. | Demonstration |
| NFR-022-AC-3 | The comment of each harness names its bound and what it does not cover. | Inspection |

## Dependencies

- **Upstream**: [FR-007](../functional/FR-007-fenced-block-heading-walk.md), [FR-008](../functional/FR-008-byte-exact-slicing.md), [FR-022](../functional/FR-022-writeback-primitives.md), [FR-073](../functional/FR-073-generic-clause-sets.md), [FR-103](../functional/FR-103-versioned-path-queries.md).
- **Downstream**: none.
