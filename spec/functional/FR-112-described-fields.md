---
id: FR-112
title: "Described fields: a record that describes a field links to what the field links to"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-058"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-075"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-107"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-109"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "traces_to"
---
# FR-112: Described fields: a record that describes a field links to what the field links to

## Description

One field can be stated in two places: as a row of a record's typed `## Properties` table, whose link columns
([FR-075](./FR-075-model-feature-extraction.md)) say what the field links to, and as a record of its own that
describes the field and links to the same kind of thing. A device's `serial` is labeled personal in the
device's table, and the record that describes `serial` in a store says it is public. Each document is valid
alone.

quire-rs SHALL let a module declare **described fields**: a record that names a field of the record it leads
to must link to what that field links to. The engine holds no archetype, verb or field name; the module
declares each.

### Shape

```yaml
traceability:
  described_fields:
    - name: a-column-keeps-the-label-of-its-field
      from: [column]                # archetype, or a list of them
      field: field_name             # frontmatter key that names the described field
      link:                         # one step, or a list of two
        - {edges: [stands_in], direction: outgoing, to: [store]}
        - {edges: [holds], direction: outgoing, to: [device]}
      edges: [carries]              # the verbs whose targets are compared
      to: [label]                   # the archetypes of the compared targets
      check: field-label-differs
```

| Key | Meaning |
|---|---|
| `name`, `check` | As in [FR-107](./FR-107-field-limits.md) |
| `from` | Archetypes of the describing records |
| `field` | The frontmatter key whose value is the name of the described field |
| `link` | The link of FR-107 from a describing record to the record that holds the field; a list of two follows the second step from each record that the first reaches, as in [FR-109](./FR-109-link-agreement.md) |
| `edges` | The verbs whose targets are compared |
| `to` | Archetypes of the compared targets; a target of another archetype is left out on both sides |

The describing record's side is its outgoing edges of `edges`, read from frontmatter and `## Relationships` rows as
[FR-058](./FR-058-upward-trace-completeness.md) reads them, so a link that the other end states by the inverse verb
counts; the link columns of its own fields are no part of it. The other side is each item that a link column
of `edges` holds in the row of the holder's `## Properties` table whose `Field` cell is the value of `field`,
with backticks left out. The two are compared as the records they resolve to, so two ways to name one record
are equal, and on both sides the ID of an acceptance criterion names the document that states it. The holder can be in another loaded member.

### Findings

The engine SHALL report a `trace:<check>` finding, advisory by default, at the describing record for each
holder where both sides state at least one target and the two sets differ. The message names the describing
record and its targets, the field, the holder and the field's targets.

Nothing is reported where the two can't be compared: the record states no `field`, or one that is not a string,
or no target; `link` leads nowhere; the holder has no such row or its row links to nothing; or a target on
either side is not loaded.
A module that requires one of these to be stated declares that by the means it has for it, and the dangling
link itself is reported as any other. Findings follow the order of
[FR-091](./FR-091-ordered-field-consistency.md).

### Load-time validation

An entry drops itself alone, named in the load failure, for a blank or duplicate `name`, an empty `from`,
`edges` or `to`, a blank `field`, a `link` of no step or of more than two, a step without `edges`, `to` or
`direction`, and a `check` that cannot form a severity key. Conflicts between modules and archetypes that
nothing declares are handled as FR-107 handles them, and so is a `field` that no `from` archetype or document has.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-112-AC-1 | A column that carries another label than the field it names yields one finding naming the column, the field, the device and both labels; one with the same label yields none, and the same holds when the column names the label by its id and the table by its `ix://` address. | Test |
| FR-112-AC-2 | A column with one of a field's two labels yields a finding, and so does one with a third label besides both; the same two in another order yield none. | Test |
| FR-112-AC-3 | A column without `field_name`, one without a label, one whose field has no row, one whose row has an empty cell, one whose store holds no device, and one with a label that isn't loaded yield no finding of the check. | Test |
| FR-112-AC-4 | A field named in backticks in the table is found; the row of another field is not read, and neither is a link column of a verb outside `edges`. An item of an archetype outside `to` in the same cell is left out, and a cell with only such an item yields nothing. The labels of the column's own `## Properties` rows are not read as its own. | Test |
| FR-112-AC-5 | Each malformed entry listed under load-time validation drops only itself, naming it; two modules declaring one name with different bodies drop both, and identical bodies are one entry; an entry naming an archetype nothing declares, or a `field` nothing has, reports `trace:undeclared-relation-vocabulary`. | Test |
| FR-112-AC-6 | With a `link` of one step the holder is the record it reaches. A store that holds two devices, whose `serial` carries different labels, yields a finding for the device the column differs from. A device in another member is compared and named with its repository, and a column that states its links as `## Relationships` rows is read. Findings are the same in any document order, advisory by default and tunable per `check`. | Test |
| FR-112-AC-7 | A column that names the criterion of another label, or whose field's cell does, yields a finding; one that names a criterion of the same label yields none. A label that states by the inverse verb that the column carries it counts as the column's label. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-112-CON-1 | The engine SHALL hold no archetype, verb or field name for described fields; the manifest declares each. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-107](./FR-107-field-limits.md) (the link), [FR-075](./FR-075-model-feature-extraction.md)
  (link columns), [FR-058](./FR-058-upward-trace-completeness.md) (edge reading, declaration drops)
- **Downstream**: modules in which a record describes a field that another record types
