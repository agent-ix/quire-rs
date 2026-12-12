---
id: SR-967175026302197768900474181941935084908
title: "Code review — quire-rs PLAT-2199 typed references across corpus members"
type: SpecReview
analysis: code-review
scope: "agent-ix/quire-rs branch plat-2199-cross-member-semantic-references vs origin/main 57eb4df; src/semantic/context.rs, src/semantic/target.rs, src/corpus/validate.rs, tests/it/cross_repo.rs, tests/fixtures/traceability/cross-repo-semantic/, spec/functional/FR-085-cross-repository-edge-resolution.md, spec/functional/FR-070-typed-properties-extraction.md, CHANGELOG.md; callers of resolve_target in relations.rs, record.rs, systems.rs and units.rs read"
review_set: subset
---

## Summary

Reviewed the PLAT-2199 change with the code-review Rust lane (rust-review, rust-style).
The change lets a typed `ix://` reference into another loaded corpus member resolve
against that member's artifacts without a module import. Three findings in the first
round, all fixed on the branch before the PR opened: one medium on behaviour, two on
spec and test evidence.

## Verdict

**PASS** after the fix round: no finding is open. Gates at the reviewed head:
`make fmt-check`, `make lint` (clippy `-D warnings`), `make validate` (227 documents,
0 failed, 42 warnings, none in FR-085 or FR-070) and `make audit-static` exit 0;
`cargo test --lib` passes, and `cargo test --test it cross_repo` gives 29 passed. The
integration tests in `corpus_cases`, `corpus_recall` and one `obligations` test fail
here on main 57eb4df as well, because the sibling module checkouts they load are absent
and the permission control cannot hold as root; they are unchanged by this diff.
`cargo deny` was not run (not installed); `Cargo.lock` and `deny.toml` are unchanged.
The CI workflow is unchanged.

Duplication: `corpus_members` is the one statement of which packages are corpus members
for the semantic layer; it is filled at the single place sibling inventories are
already pushed (`validate_view_findings`). `is_corpus_member` is the one comparison, and
`resolve_target` is the one decision every typed reference cell goes through
(relations, record cells, record references, systems), so no second copy exists.

Alignment: counterparts are the frontmatter edge resolver of FR-085 (same case rule,
ASCII case-insensitive identities, and the same symmetric reach), the
`imported_artifacts` inventory producer (sibling artifacts were already listed there,
unchanged), and the type and unit token resolver in `units.rs`, which still consults
only `imports`. That last difference is intended and now stated in FR-085: imports
choose which vocabularies bare type and unit names draw from, while an `ix://` cell
names its target in full. The serialized `BundleIndex` gains an optional
`corpusMembers` key, skipped when empty, so existing JSON round-trips unchanged and
FR-070's input shape documents it.

## Findings

| ID | Severity | Summary | Refs |
| --- | --- | --- | --- |
| FND-001 | medium | A corpus member that holds no artifact would fall through to the "imported package without inventory" branch and lower its cells unchecked, so a reference into an empty member passed silently. | src/semantic/target.rs:117 |
| FND-002 | medium | The FR-085 bullet and FR-085-AC-27 said the refusal names "a loaded member", but the `target-not-id` message is unchanged and does not; the spec promised wording the code does not produce. | spec/functional/FR-085-cross-repository-edge-resolution.md |
| FND-003 | low | The integration tests witness `## Relationships` rows only; the empty-member case and the case-insensitive member match had no test at the shared resolution point that record cells also use. | tests/it/cross_repo.rs |

## Dispositions

| FND | Outcome | Reason |
| --- | --- | --- |
| FND-001 | fixed | A member's inventory is authoritative even when empty (`package_indexed` is true for a member), so `ix://o/empty/x` is an unknown id; asserted in FR-085-AC-28. |
| FND-002 | fixed | The bullet and AC-27 now say the cell is refused with the same `target-not-id` finding as any unresolved target; no message changed, so FR-075 and the semantic fixture expectations stand. |
| FND-003 | fixed | Unit test `a_corpus_member_is_reached_without_an_import_and_its_inventory_is_authoritative` (FR-085-AC-28) drives `resolve_target` directly: member hit with object type, upper-case member, unknown id, empty member, and a non-member non-import package. |
