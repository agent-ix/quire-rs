---
id: FR-102
title: "Clause text overlay: a holder's own clause text attached by clause id, for reading only"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-073"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-083"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-001"
    type: "traces_to"
---
# FR-102: Clause text overlay: a holder's own clause text attached by clause id, for reading only

## Description

A clause set whose `rights.text` is `none` carries clause ids, force,
applicability and expected outputs but no clause text, and may carry no titles.
A **clause text overlay** lets the holder of a licensed copy of the source attach
the title and text of each clause from that copy, kept apart from the module, so a
reader sees the text beside the clause. The overlay is for reading. It never takes
part in evaluation, diff or publishability.

An overlay file (`schemaVersion: clause-text-overlay-v1`, JSON or YAML) carries:

- `set`: the exact clause-set key `authority/id@version` it attaches to.
- `entries`: a map from clause id to an object with optional `title` and
  optional `text`.

An overlay has no `rights` field. Its contents are always treated as text its
holder may use locally but may not publish.

The engine exposes:

```rust
pub fn load_text_overlay(path: &Path) -> Result<TextOverlay, OverlayError>
pub fn apply_text_overlay(set: &ClauseSet, overlay: &TextOverlay) -> Result<OverlaidClauseSet, OverlayError>
```

`OverlaidClauseSet` is a read-only view: each clause of the set, in the set's
order, with the overlay's title and text when present and marked `missing` when
the overlay has no entry. It is a distinct type from `ClauseSet` and offers no
evaluation, diff or publishability entry point. `ClauseSet::evaluate`,
`diff_clause_sets` and `check_publishable` take no overlay.

An overlay is never part of a module: the manifest has no key for it, and a
`clause_sets` or `crosswalk_sets` entry whose file is an overlay fails load.

## Rationale

Paywalled standards cannot ship with their text, and teams still need to read the
clause they are recording evidence against. The holder of a licensed copy can
supply the text locally. Keeping the overlay out of evaluation means a teammate
or CI job without the overlay gets exactly the same binding and discharge results,
so the overlay changes what a person reads and nothing that a report decides.
Keeping it out of modules means no publishing route can carry it.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-102-AC-1 | A synthetic overlay for an `example.invalid` set with `text: none` loads, and `apply_text_overlay` returns every clause of the set in order, with title and text where the overlay has an entry and `missing` where it has none. | Test |
| FR-102-AC-2 | `apply_text_overlay` fails when the overlay's `set` key differs from the set's key in authority, id or version, naming both keys. | Test |
| FR-102-AC-3 | `apply_text_overlay` fails on an entry for a clause id the set does not contain, naming that id. | Test |
| FR-102-AC-4 | `apply_text_overlay` fails for a set whose `rights.text` is not `none`. | Test |
| FR-102-AC-5 | `ClauseSet::evaluate` returns an identical binding report for the same set and context whether or not an overlay for it was loaded and applied in the same process. | Test |
| FR-102-AC-6 | A module whose `clause_sets` lists an overlay file fails load naming the file. | Test |
| FR-102-AC-7 | No `OverlayError` message or `Debug` output contains the fixture's title or text sentinel. | Test |
| FR-102-AC-8 | `OverlaidClauseSet` has no method that returns a binding, diff or publishability result. | Inspection |

## Constraints

Fixtures SHALL be original synthetic content with `example.invalid` authorities.
No real publication name, clause identifier or text appears in the repository.

## Dependencies

- **Upstream**: [FR-073](./FR-073-generic-clause-sets.md), [FR-083](./FR-083-clause-set-publishability.md)
- **Downstream**: `agent-ix/quoin`, which places overlays under the user config root, outside every git work tree, and shows them only to the person who holds them.
