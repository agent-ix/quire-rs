---
id: SR-967175026302197768900474181941935084907
title: "Code review — quire-rs PLAT-2185 empty projection honours justified absences (PR 828)"
type: SpecReview
analysis: code-review
scope: "agent-ix/quire-rs PR 828 diff vs origin/main; src/corpus/vocabulary_coverage.rs, tests/it/vocabulary_coverage.rs, spec/functional/FR-059-declared-vocabulary-coverage.md, CHANGELOG.md; coverage_records and the per-value residue loop read in the same file"
review_set: subset
---

## Summary

Reviewed PR 828 (PLAT-2185) with the code-review Rust lane (rust-review, rust-style).
One high finding: the fix added a third place deciding whether a vocabulary value is
unowned. It is fixed in this PR by giving that decision one home.

## Verdict

**FAIL** before the fix round — FND-001 is a duplication finding. After the fix round
it is fixed (see Dispositions). Gates at the fixed head: `make fmt-check`, `make lint`
(clippy `-D warnings`), `make validate`, `make audit-static` exit 0;
`cargo test --test it vocabulary_coverage` 14 passed and the crate's unit tests for the
module 2 passed. `cargo deny` was not run here (not installed); the PR does not change
`Cargo.lock` or `deny.toml`.

Alignment: the counterparts are the per-value warning loop and `coverage_records`
(FR-059-AC-9), which read the same `Classification`. The changed message is not parsed
anywhere: searched quire-rs and the module repos available here for its old wording and
found only its definition. The new test fails if the count includes excused values
(the message would read 4 of 4) or if the all-excused bundle still reports. The CI
workflow is not changed.

## Findings

| ID | Severity | Summary | Refs |
| --- | --- | --- | --- |
| FND-001 | high | The empty-projection branch decides "unanswered" with its own `!excused.contains_key` filter, beside the per-value loop's `owned \|\| excused` test and `coverage_records`' owned/excused/unowned chain: three statements of one rule, so a change to it (for example how a claimed-and-excused value counts) must be made three times. | src/corpus/vocabulary_coverage.rs:306 |

## Dispositions

| FND | Outcome | Reason |
| --- | --- | --- |
| FND-001 | fixed | `Classification::state_of` (line 178) is the one decision; `is_unowned`, the empty-projection count, the per-value loop and `coverage_records` all read it. |
