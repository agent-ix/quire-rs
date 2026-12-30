---
id: FR-101
title: "Crosswalk sets: versioned mappings between two clause sets, held apart from both"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-073"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-083"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-013"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-001"
    type: "traces_to"
---
# FR-101: Crosswalk sets: versioned mappings between two clause sets, held apart from both

## Description

> **CR note (2026-12-29):** this requirement was withdrawn on 2026-12-26
> (PLAT-2752), because it was not built, no module was known to use the format and
> the project that owned it was complete. A module uses it, so it is restored and
> built. The criterion ids are the same, and AC-10 to AC-12 are new.

A **crosswalk set** is a module file that maps the clauses of one clause set to
the clauses of another. It has its own key `authority/id@version`, its own
`rights` and its own provenance, so a mapping can be authored, versioned and
distributed apart from both sets it connects. A module declares crosswalk sets in
the manifest key `crosswalk_sets`, a list of module-relative paths, the way it
declares `clause_sets` ([FR-083](./FR-083-clause-set-publishability.md)).

A crosswalk set file (`schemaVersion: crosswalk-set-v1`, JSON or YAML) carries:

- `authority`, `id`, `title`, `version`: the set's key and name.
- `rights`: the [FR-073](./FR-073-generic-clause-sets.md) `ClauseSetRights`
  shape. `text` governs the row rationales. As in a clause set, `licence`,
  `attribution` and `share_alike` are notes for a reader of the file, and the
  engine does not keep them.
- `provenance`: `method` (free text naming how the rows were made) and an
  optional `basis` naming any public method the relationships follow.
- `from` and `to`: the two clause-set keys, each an exact
  `authority/id@version`. `from` and `to` differ.
- `rows`: each with `fromClause`, `toClause`, `relationship`, an optional
  `strength`, an optional `sourceRelation`, and a non-empty `rationale`.

The file holds only the members that
`schemas/input/crosswalk-set-v1.schema.json` declares, each once, and is read under
the rules of a clause-set file ([FR-073](./FR-073-generic-clause-sets.md)). A
rationale is text, so a set whose `rights.text` is `none` holds no rows.

`relationship` is one of five set-theory values: `equal`, `subset_of`,
`superset_of`, `intersects_with`, `no_relationship`. They state how far the
subject matter of the two clauses overlaps, read from `fromClause` to
`toClause`. None of them states that evidence for one clause discharges the
other; the engine has no such relation and consumers SHALL NOT derive one.
`strength`, when present, is an integer from 1 to 10 recording the author's
judgement of the overlap; it is carried, never computed or combined.
`sourceRelation`, when present, is the `relation` that the row had as an inline
crosswalk before it moved to the set, so that a pointer (`informative`) stays
distinct from an overlap (`partial`).

Crosswalks declared inside a clause set ([FR-073](./FR-073-generic-clause-sets.md)
`crosswalks`, relations `equivalent`, `partial`, `informative`) keep loading and
validating as before. The engine does not convert one vocabulary into the other.

The engine exposes, as pure functions over loaded data:

```rust
pub fn resolve_crosswalk_set<'a>(
    set: &CrosswalkSet,
    loaded: impl IntoIterator<Item = &'a ClauseSet>,
) -> CrosswalkResolution
pub fn crosswalk_index(modules: &[LoadedModule]) -> CrosswalkIndex
```

`resolve_crosswalk_set` reports, for each side, whether a clause set with that
exact key is among `loaded` (`available` or `unavailable`) and, for an available
side, each clause id that a row names and the set does not contain
(`unknown_clauses`).
`crosswalk_index` gathers every inline crosswalk and every crosswalk-set row of
the given modules into one index that can be looked up from either end, each
entry tagged with its origin (inline in a named clause set, or a named crosswalk
set), its direction and its own vocabulary, with a row's `sourceRelation`. An entry whose origin has
`rights.text: licensed` carries no rationale.

`LoadedModule::crosswalk_sets` and `Registry::crosswalk_sets` give the loaded sets.
When two modules contribute one key with different contents, the registry keeps the
first, as for clause sets, and strict loading refuses. `crosswalk_index` and
`resolve_crosswalk_set` also take the first set with a key, of clause sets and of
crosswalk sets, and skip later ones.

A crosswalk set whose `rights.text` is `licensed` is restricted, and
`check_publishable` reports it with the clause sets it already reports, marked as
a crosswalk set. The report never carries a rationale.

## Rationale

An inline crosswalk lives in its source clause set, so a mapping between two sets
the author does not own has no home, and a corrected mapping forces a new release
of the clause set. Mappings also have their own provenance and their own rights:
a module may publish a clause set and keep its mappings private, or the reverse.
The five relationships follow the set-theory approach of NIST IR 8477, a public
method, so a mapping can be compared with mappings others publish. A crosswalk is
an aid to reading; treating it as discharge would let one clause's evidence close
another clause without a person deciding so.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-101-AC-1 | A module whose manifest lists a synthetic `example.invalid` crosswalk set under `crosswalk_sets` loads, and the set round-trips through JSON and YAML with every field and row order unchanged, other than the three notes in `rights` that the engine does not keep. | Test |
| FR-101-AC-2 | A `crosswalk_sets` value that is not a list of strings, a path escaping the module root, or a file without `rights` fails load with an error naming the key or the file. | Test |
| FR-101-AC-3 | Loading rejects a row with an unknown `relationship`, an empty or whitespace-only `rationale`, a `strength` outside 1 to 10, a duplicate (`fromClause`, `toClause`) pair, a set whose `from` equals `to`, and rows in a set with `rights.text: none`; each error names the set key and the row's clause ids. | Test |
| FR-101-AC-4 | `resolve_crosswalk_set` against loaded sets that contain both sides returns both sides `available` and no findings; with rows naming a clause id absent from the `to` set it returns one entry in `unknown_clauses`, naming that id and side. | Test |
| FR-101-AC-5 | With the `to` set not loaded, or loaded at a different version, `resolve_crosswalk_set` returns that side `unavailable` and checks no row against it; the call does not fail. | Test |
| FR-101-AC-6 | `crosswalk_index` over a module holding one inline crosswalk and one crosswalk set returns both entries; a lookup by the target clause finds each entry, and each entry carries its origin and its own relation value unchanged, and a row its `sourceRelation`. | Test |
| FR-101-AC-7 | `check_publishable` reports a crosswalk set with `rights.text: licensed`, marked as a crosswalk set, with its number of rows, and does not report one with `text: original`; no field or `Debug` output of the report, or of the index over that set, contains the fixture's rationale sentinel. | Test |
| FR-101-AC-8 | No public type or function of the clause engine accepts a crosswalk entry and returns a binding, discharge or compliance value; a scan of the crosswalk module's public API finds none. | Inspection |
| FR-101-AC-9 | A module with no `crosswalk_sets` key loads as before, and every existing FR-073 inline-crosswalk test passes unchanged. | Test |
| FR-101-AC-10 | A member that the schema does not declare, at the root, in `rights`, `provenance`, `from`, `to` or a row, and a member given twice, fail load with an error naming the file, the member and, for a row, its clause ids. | Test |
| FR-101-AC-11 | Of two modules that contribute one crosswalk-set key with different contents the first is kept and a `DuplicateCrosswalkSet` diagnostic names the key and both modules; equal contents give no diagnostic, and strict loading refuses the conflict. `crosswalk_index` holds the rows of the first only, and `resolve_crosswalk_set` checks against the first of two clause sets with one key. | Test |
| FR-101-AC-12 | When `rows`, a row or another object of the file has the wrong JSON type, the load error names the place and holds no text of a rationale. The same holds for the text of a clause in a clause-set file. | Test |

## Constraints

Fixtures SHALL be original synthetic content with `example.invalid` authorities.
No real publication name, clause identifier or mapping appears in the repository.

## Dependencies

- **Upstream**: [FR-013](./FR-013-archetype-loader.md), [FR-073](./FR-073-generic-clause-sets.md), [FR-083](./FR-083-clause-set-publishability.md)
- **Downstream**: `agent-ix/quoin` installs modules with crosswalk sets; `agent-ix/dossier` for the crosswalk list, the suggestions and the related-clauses view; `agent-ix/quire-cli` for `quire publish-check`.
