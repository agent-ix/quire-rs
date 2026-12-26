---
id: FR-101
title: "Crosswalk sets: versioned mappings between two clause sets, held apart from both"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-073"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-083"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-001"
    type: "traces_to"
---
# FR-101: Crosswalk sets: versioned mappings between two clause sets, held apart from both

> **RETIRED (PLAT-2752):** Standalone crosswalk sets were never implemented.
> Quire refuses the `crosswalk_sets` manifest key. The inline crosswalks of
> [FR-073](./FR-073-generic-clause-sets.md) remain supported. The proposal and its
> criterion IDs are retained for history, and their verification is withdrawn.

## Description

A **crosswalk set** is a module file that maps the clauses of one clause set to
the clauses of another. It has its own key `authority/id@version`, its own
`rights` and its own provenance, so a mapping can be authored, versioned and
distributed apart from both sets it connects. A module declares crosswalk sets in
the manifest key `crosswalk_sets`, a list of module-relative paths, the way it
declares `clause_sets` ([FR-083](./FR-083-clause-set-publishability.md)).

A crosswalk set file (`schemaVersion: crosswalk-set-v1`, JSON or YAML) carries:

- `authority`, `id`, `title`, `version`: the set's key and name.
- `rights`: the [FR-073](./FR-073-generic-clause-sets.md) `ClauseSetRights`
  shape. `text` governs the row rationales.
- `provenance`: `method` (free text naming how the rows were made) and an
  optional `basis` naming any public method the relationships follow.
- `from` and `to`: the two clause-set keys, each an exact
  `authority/id@version`. `from` and `to` differ.
- `rows`: each with `fromClause`, `toClause`, `relationship`, an optional
  `strength`, and a non-empty `rationale`.

`relationship` is one of five set-theory values: `equal`, `subset_of`,
`superset_of`, `intersects_with`, `no_relationship`. They state how far the
subject matter of the two clauses overlaps, read from `fromClause` to
`toClause`. None of them states that evidence for one clause discharges the
other; the engine has no such relation and consumers SHALL NOT derive one.
`strength`, when present, is an integer from 1 to 10 recording the author's
judgement of the overlap; it is carried, never computed or combined.

Crosswalks declared inside a clause set ([FR-073](./FR-073-generic-clause-sets.md)
`crosswalks`, relations `equivalent`, `partial`, `informative`) keep loading and
validating as before. The engine does not convert one vocabulary into the other.

The engine exposes, as pure functions over loaded data:

```rust
pub fn resolve_crosswalk_set(set: &CrosswalkSet, loaded: &[ClauseSet]) -> CrosswalkResolution
pub fn crosswalk_index(module_sets: &[LoadedModule]) -> CrosswalkIndex
```

`resolve_crosswalk_set` reports, for each side, whether a clause set with that
exact key is among `loaded` (`available` or `unavailable`) and, for an available
side, every row whose clause id the set does not contain (`unknown-clause`).
`crosswalk_index` gathers every inline crosswalk and every crosswalk-set row of
the given modules into one index that can be looked up from either end, each
entry tagged with its origin (inline in a named clause set, or a named crosswalk
set), its direction and its own vocabulary.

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
| FR-101-AC-1 | (RETIRED) A module whose manifest lists a synthetic `example.invalid` crosswalk set under `crosswalk_sets` loads, and the set round-trips through JSON and YAML with every field and row order unchanged. | Withdrawn |
| FR-101-AC-2 | (RETIRED) A `crosswalk_sets` value that is not a list of strings, a path escaping the module root, or a file without `rights` fails load with an error naming the key or the file. | Withdrawn |
| FR-101-AC-3 | (RETIRED) Loading rejects a row with an unknown `relationship`, an empty or whitespace-only `rationale`, a `strength` outside 1 to 10, a duplicate (`fromClause`, `toClause`) pair, and a set whose `from` equals `to`; each error names the set key and the row's clause ids. | Withdrawn |
| FR-101-AC-4 | (RETIRED) `resolve_crosswalk_set` against loaded sets that contain both sides returns both sides `available` and no findings; with a row naming a clause id absent from the `to` set it returns one `unknown-clause` finding naming that id and side. | Withdrawn |
| FR-101-AC-5 | (RETIRED) With the `to` set not loaded, or loaded at a different version, `resolve_crosswalk_set` returns that side `unavailable` and checks no row against it; the call does not fail. | Withdrawn |
| FR-101-AC-6 | (RETIRED) `crosswalk_index` over a module holding one inline crosswalk and one crosswalk set returns both entries; a lookup by the target clause finds each entry, and each entry carries its origin and its own relation value unchanged. | Withdrawn |
| FR-101-AC-7 | (RETIRED) `check_publishable` reports a crosswalk set with `rights.text: licensed`, marked as a crosswalk set, and does not report one with `text: original`; no field or `Debug` output contains the fixture's rationale sentinel. | Withdrawn |
| FR-101-AC-8 | (RETIRED) No public type or function of the clause engine accepts a crosswalk entry and returns a binding, discharge or compliance value; a scan of the crosswalk module's public API finds none. | Withdrawn |
| FR-101-AC-9 | (RETIRED) A module with no `crosswalk_sets` key loads as before, and every existing FR-073 inline-crosswalk test passes unchanged. | Withdrawn |

## Constraints

Fixtures SHALL be original synthetic content with `example.invalid` authorities.
No real publication name, clause identifier or mapping appears in the repository.

## Dependencies

- **Upstream**: [FR-073](./FR-073-generic-clause-sets.md), [FR-083](./FR-083-clause-set-publishability.md)
- **Downstream**: `agent-ix/quire-cli` for a crosswalk view and publish-check output; `agent-ix/quoin` for the related-clauses view beside the requirements mapping matrix.
