---
id: SR-967175026302197768900474181941935084909
title: "Code review — quire-rs PLAT-2184 acyclic check over relationship rows"
type: SpecReview
analysis: code-review
scope: "agent-ix/quire-rs branch plat-2184-acyclic-relationship-rows vs plat-2199-cross-member-semantic-references; src/corpus/required_relations.rs, src/corpus/validate.rs, src/validate_document.rs, tests/it/cross_repo.rs, tests/fixtures/traceability/acyclic-rows/, spec/functional/FR-058-upward-trace-completeness.md, CHANGELOG.md; callers of check_acyclic, semantic_context and extract_relations read"
review_set: subset
---

## Summary

Reviewed the PLAT-2184 change with the code-review Rust lane (rust-review, rust-style).
`traceability.acyclic_edges` now walks `## Relationships` rows as well as frontmatter
edges, so a loop of typed parent rows is reported once as `cyclic-<verb>`. Three
findings in the first round, all fixed on the branch before the PR opened.

## Verdict

**PASS** after the fix round: no finding is open. Gates at the reviewed head:
`make fmt-check`, `make lint` (clippy `-D warnings`), `make validate` (227 documents,
0 failed) and `make audit-static` exit 0; `cargo test --lib` gives 842 passed, and
`cargo test --test it` gives 1120 passed with the same 14 environment failures as main
(`corpus_cases`, `corpus_recall`, one `obligations` test: sibling checkouts absent,
permission control cannot hold as root). Both new tests fail with the `src/` change
stashed, so they witness the fix.

Duplication: the bundle index builder moved out of `validate_view_findings` into
`semantic_index_of`, now the one place it is built, read by document validation and the
acyclic check. `relationship_rows` reuses `semantic_context` and `extract_relations`, so
rows are qualified and resolved by the same code document validation runs; the archetype
lookup was factored into `semantic_archetype` and both callers use it. Target slots are
located with `Spec::reference_member` and `slot_of`, the lookup frontmatter edges use.

Alignment: counterparts are frontmatter edges in the same check (dangling edges close no
cycle, rows likewise), the FR-085 cross-member resolution (a row into another member is
an edge there too, and the path labels nodes by repository), and the semantic layer's
`no-bundle-package` rule (a member without an identity has no rows read). Cost is
bounded: rows are read only for verbs in `acyclic_edges`, only for documents whose text
contains the verb, and each member's index is built once and only when needed.

## Findings

| ID | Severity | Summary | Refs |
| --- | --- | --- | --- |
| FND-001 | medium | Rows are read whatever the posture, while document validation reads them only under strict; the spec did not say which, so a reader could expect the check to need `--strict`. | src/corpus/required_relations.rs, spec/functional/FR-058-upward-trace-completeness.md |
| FND-002 | low | The tests covered row-only loops; the spec says frontmatter edges and rows are one graph, and no test closed a loop with one of each. | tests/it/cross_repo.rs |
| FND-003 | low | First draft tagged the check `FR-058-AC-38`, an id already in use. | src/corpus/required_relations.rs |

## Dispositions

| FND | Outcome | Reason |
| --- | --- | --- |
| FND-001 | fixed | FR-058 states that rows are read in every posture, as frontmatter edges are, and AC-53 and the single-member test assert the loop under the OKF posture too. |
| FND-002 | fixed | The single-member test adds a frontmatter `parent_unit` edge closed by a row and asserts one finding. |
| FND-003 | fixed | Renumbered to `FR-058-AC-53`, the next free id; `make audit-static` and `make validate` pass. |
