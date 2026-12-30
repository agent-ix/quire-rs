---
id: FR-111
title: "Single owner: a value is listed under one document only"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-057"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-058"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-107"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-110"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "traces_to"
---
# FR-111: Single owner: a value is listed under one document only

## Description

Records can list values that belong to exactly one of the documents above them: the kinds of device a site
is responsible for, listed in the inventories the site holds. Two sites can then each claim one kind, and no
check of a single document sees it.

quire-rs SHALL let a module declare a **single owner**: a value that the linked records of one document list
must be listed by the linked records of no other. The engine holds no archetype, verb, section or column; the
module declares each.

### Shape

```yaml
traceability:
  single_owner:
    - name: a-kind-has-one-site
      from: [site]                  # archetype, or a list of them
      link: {edges: [holds], direction: outgoing, to: [inventory]}
      lists: {section: Contents, item_column: Kind}
      check: kind-at-two-sites
```

| Key | Meaning |
|---|---|
| `name`, `check` | As in [FR-107](./FR-107-field-limits.md) |
| `from` | Archetypes of the owners |
| `link` | The link of FR-107 from an owner to the records that list its values |
| `lists` | The table of a linked record: its `section` and the `item_column` whose cells each hold one value |

The table and its values are read as [FR-110](./FR-110-row-names.md) reads a table and its names: comments are
left out, and a cell of several links is one value. An empty cell lists nothing, and so does a linked record
without the section or the column.

An owner that the model-level `exclude` ([FR-050](./FR-050-declarative-coverage-computation.md)) matches is
none. Its path is read below the root of the member that holds it, whichever member the findings are for.

### Findings

The engine SHALL report a `trace:<check>` finding, advisory by default, for:

- each value listed under more than one owner, once, naming the value, every owner of it and the records that
  list it there. The finding is at the first of the owners, by repository and then by id;
- each dangling edge of `link`, naming the target as authored, and each part of a linked record's `lists`
  section that is not read, as [FR-109](./FR-109-link-agreement.md) reports them, at each owner that links to
  the record. The values there are unknown.

A value listed several times under one owner, in one record or in several, has one owner. A record that two
owners link to lists its values under both. Owners of different archetypes are compared with each other, and
owners in several loaded members are too. A finding names a record that states no `id` by
its uuid, or by its path when it has none. Findings follow the order of
[FR-091](./FR-091-ordered-field-consistency.md).

### Load-time validation

An entry drops itself alone, named in the load failure, for a blank or duplicate `name`, an empty `from`, a
`link` without `edges`, `to` or `direction`, an unknown `direction`, a missing or blank `section` or
`item_column`, and a `check` that cannot form a severity key. Conflicts between modules and archetypes that
nothing declares are handled as FR-107 handles them.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-111-AC-1 | Two sites whose inventories list one kind yield one finding naming the kind, both sites and both inventories; two sites whose inventories share no kind yield none. | Test |
| FR-111-AC-2 | A kind listed twice in one inventory, and in two inventories of one site, yields no finding; a third site with a shared kind is named in the one finding for that kind. | Test |
| FR-111-AC-3 | An inventory that two sites hold yields a finding for each kind it lists; an inventory that no site holds yields none. | Test |
| FR-111-AC-4 | A kind plain in one table and in backticks in another is one kind; empty cells, an inventory without the section and one without the column list none. | Test |
| FR-111-AC-5 | A dangling edge of `link`, a row outside every table and a table with two `Kind` columns each yield a finding at the site that links there. | Test |
| FR-111-AC-6 | Each malformed entry listed under load-time validation drops only itself, naming it; two modules declaring one name with different bodies drop both, and identical bodies are one entry; an entry naming an archetype nothing declares reports `trace:undeclared-relation-vocabulary`. | Test |
| FR-111-AC-7 | Sites in two loaded members that share a kind yield one finding, naming the repository of the other site; an edge authored from the inventory with the declared inverse label, or as a `## Relationships` row, is read; findings are the same in any document order, advisory by default and tunable per `check`. | Test |
| FR-111-AC-8 | With `exclude: ['spec/archive/**']`, a site in the archive of one member and a site of another that share a kind yield no finding; an archived site and two others in three members yield one finding that names the two others. | Test |
| FR-111-AC-9 | A cell of several links is one kind, stated whole, and no kind of its links; a comment in a cell is no part of the kind, and a cell with a comment only lists none. | Test |
| FR-111-AC-10 | A site without an `id` is named by its uuid, or by its path when it has none, in the finding for a shared kind and in the one for a dangling edge. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-111-CON-1 | The engine SHALL hold no archetype, verb, section or column for a single owner; the manifest declares each. | Design | Inspection |
| FR-111-CON-2 | The engine SHALL read the owners and their records once for a corpus, not once for each member. | Performance | Inspection |

## Dependencies

- **Upstream**: [FR-107](./FR-107-field-limits.md) (the link), [FR-110](./FR-110-row-names.md) (tables and
  names), [FR-058](./FR-058-upward-trace-completeness.md) (edge reading, declaration drops)
- **Downstream**: modules in which one document owns the values that its records list
