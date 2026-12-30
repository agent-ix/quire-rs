---
id: FR-110
title: "Row names: a name used in a document is a row of its table"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-057"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-058"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-108"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-109"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "traces_to"
---
# FR-110: Row names: a name used in a document is a row of its table

## Description

A document can define things as rows of a table and name them again elsewhere: a stage that follows another
stage of the same table, or a section that states the last stage. Such a name is text, not a link to a
record, so nothing notices one that no row has.

quire-rs SHALL let a module declare **row names**: places of a document whose names are each a row of
a table in the same document. The engine holds no archetype, section or column; the module declares each.

### Shape

```yaml
traceability:
  row_names:
    - name: a-stage-name-is-a-stage
      from: [plan]                  # archetype, or a list of them
      rows: {section: Stages, item_column: Stage}
      named_in:
        - {section: Stages, item_column: Follows}
        - {section: Last Stage}     # no column: the text of the section
      check: unknown-stage
```

| Key | Meaning |
|---|---|
| `name` | Entry name, distinct within the module |
| `from` | Archetypes whose documents are checked |
| `rows` | The table whose rows are named: its `section`, a heading or a list of headings ([FR-050](./FR-050-declarative-coverage-computation.md) section names), and the `item_column` that holds the names |
| `named_in` | A non-empty list of places that use the names. With `item_column`, each cell of that column in the tables under `section` holds one name. Without it, the text of `section` is one name |
| `check` | The token of the `trace:<check>` finding ([FR-057](./FR-057-corpus-check-severity.md)) |

### Reading a name

- Every table under a declared section that has the column once is read, and their rows form one list. Column
  names compare without ASCII case. A column header is read without code, emphasis or link marks.
- A name is the text of a cell without its HTML comments, the code or emphasis marks around it and the link
  around it. Two names are equal when their text is, case included.
- A link is taken off only when the whole text is one link. A cell holds one name, so a list of names, links
  included, is one unknown name: `[a](#a), [b](#b)` is not read as `a`.
- An empty cell names nothing, and so does one that holds a comment only.
- The text of a section is its own lines. Those of its subsections, comments and thematic breaks (`---`,
  `***`, `___`) are left out. One line of text is one name, read as a cell is. A section without text names
  nothing.

### Findings

For each `from` document the engine SHALL report a `trace:<check>` finding, advisory by default and at the
line it concerns, for:

- each name of a `named_in` place that no row of `rows` has, naming the place and the name. A document that
  has no `rows` table has no row, so each name it uses is reported;
- a `named_in` section without `item_column` that holds more than one line of text;
- each part of a declared table section that is not read: a line that looks like a row and is in no table, a
  row with more cells than its header, and a table that has the column more than once, as
  [FR-109](./FR-109-link-agreement.md) reports them.

A `named_in` section or column that the document does not have names nothing and yields nothing. Whether a
section, a column or a cell is required is the concern of the archetype. A finding is reported by the member
that holds the document. Findings follow the order of [FR-091](./FR-091-ordered-field-consistency.md).

### Load-time validation

An entry drops itself alone, named in the load failure, for a blank or duplicate `name`, an empty `from`, a
missing or blank `section`, a blank or null `item_column`, a `rows` without one, an empty `named_in`, and a
`check` that cannot form a severity key. It also drops itself for a `named_in` place that `rows` itself is:

- one with the `item_column` of `rows` and no `section` outside those of `rows`, because every name in it is
  a row;
- one without `item_column` that names a `section` of `rows`, because the text there is a table and never one
  name.

Conflicts between modules and archetypes that nothing declares are
handled as [FR-107](./FR-107-field-limits.md) handles them.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-110-AC-1 | A plan whose `Follows` cells and `Last Stage` section each name a stage of its table yields no finding, with names plain or in backticks and in rows above or below the one they name. | Test |
| FR-110-AC-2 | A `Follows` cell and a `Last Stage` section that name no stage each yield one finding at their line naming the place and the name; a name that differs only in case and a cell that lists two stages do too. | Test |
| FR-110-AC-3 | An empty `Follows` cell, a table without that column, and a document without the `Last Stage` section or with an empty one or one that holds a comment only yield no finding. | Test |
| FR-110-AC-4 | A document that names a stage and has no stage table, or one without the `Stage` column, yields a finding for each name; with `section` a list of headings, a name in the tables under any of them is found. | Test |
| FR-110-AC-5 | A `Last Stage` section of two lines, a row cut off from its table by a blank line, a row with more cells than its header, and a table with two `Follows` columns each yield a finding. | Test |
| FR-110-AC-6 | Each malformed entry listed under load-time validation drops only itself, naming it; two modules declaring one name with different bodies drop both, and identical bodies are one entry; an entry naming an archetype nothing declares reports `trace:undeclared-relation-vocabulary`. | Test |
| FR-110-AC-7 | Findings are advisory by default and tunable per `check` through the FR-057 registry, and in a corpus of two members each document is checked against its own table and reported once. | Test |
| FR-110-AC-8 | A cell and a section line of several links, separated by a comma, a word or nothing, are each one unknown name that the finding states whole; one link, with a title, brackets in its target, a target in angle brackets or a reference label, is its text. | Test |
| FR-110-AC-9 | A comment in a cell of `rows` or of a `named_in` column is no part of the name, and a cell with a comment only names nothing. A `Last Stage` section of one line and thematic breaks names that line; one of thematic breaks only names nothing; two lines with a break between them yield a finding. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-110-CON-1 | The engine SHALL hold no archetype, section or column for row names; the manifest declares each. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-058](./FR-058-upward-trace-completeness.md) (declaration drops),
  [FR-108](./FR-108-row-order.md) and [FR-109](./FR-109-link-agreement.md) (tables, and lines outside them)
- **Downstream**: modules whose documents name rows of their own tables
