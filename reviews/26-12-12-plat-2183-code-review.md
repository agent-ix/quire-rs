---
id: SR-967175026302197768900474181941935084906
title: "Code review — quire-rs PLAT-2183 duplicate id and uuid findings (PR 827)"
type: SpecReview
analysis: code-review
scope: "agent-ix/quire-rs PR 827 diff vs origin/main; src/corpus/validate.rs, tests/it/bundle_validate.rs, spec/functional/FR-038-okf-bundle-validation.md, CHANGELOG.md; callers and indices read in src/corpus/spec.rs, src/diagnostic.rs"
review_set: subset
---

## Summary

Reviewed PR 827 (PLAT-2183) with the code-review Rust lane (rust-review, rust-style).
One high finding: the first version kept its own `id` index beside the corpus's
first-wins index, a second implementation of one rule. It is fixed in this PR.

## Verdict

**FAIL** before the fix round — FND-001 is a duplication finding. After the fix round
every finding is fixed (see Dispositions). Gates at the fixed head: `make fmt-check`,
`make lint` (clippy `-D warnings`), `make validate`, `make audit-static` exit 0;
`cargo test --test it bundle_validate` 21 passed and `cargo test --test it corpus_`
51 passed. `cargo deny` was not run here (not installed); the PR does not change
`Cargo.lock` or `deny.toml`, and CI's License Check passed.

Alignment: the counterpart for `duplicate-id` is `Spec::from_members`, which decides the
first holder of each artifact key per member and records `DuplicateArtifactId`. After the
fix the check asks `Spec::by_id` for that decision. Nothing indexes `uuid`, so the uuid
check is the only definition. Searched `src/` for `DuplicateArtifactId`, `uuid` maps and
`by_id`. The CI workflow is not changed.

## Findings

| ID | Severity | Summary | Refs |
| --- | --- | --- | --- |
| FND-001 | high | `report_duplicate_identities` kept a second `BTreeMap` index of `id` to first holder, re-deciding what `Spec::from_members` already decides (first-wins per member). Two implementations of one rule: a change to how the corpus keys or orders holders would leave this check reporting a different first holder than by-id lookup returns. | src/corpus/validate.rs:398 |
| FND-002 | low | No test covered an id-less document, which the corpus keys by uuid; nothing showed such a pair is reported once (as `duplicate-uuid`) rather than twice. | tests/it/bundle_validate.rs:939 |

## Dispositions

| FND | Outcome | Reason |
| --- | --- | --- |
| FND-001 | fixed | The id pass now asks `spec.by_id(&doc.id)` and reports when it answers with another document; the local id map is gone. |
| FND-002 | fixed | The test adds two id-less documents sharing a uuid and asserts one `duplicate-uuid` at the later path and no `duplicate-id`. |
