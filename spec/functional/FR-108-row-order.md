---
id: FR-108
title: "Row order: a table's stated order held to the links between the records it lists"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-091"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-057"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-058"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-107"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "traces_to"
---
# FR-108: Row order: a table's stated order held to the links between the records it lists

Tracked by Linear PLAT-3233.

## Description

A record can list other records in the order they are to be handled, in a table with an order column. The
records themselves state what each depends on. Nothing compares the two, so a plan can handle a record
before one it depends on.

quire-rs SHALL let a module declare a **row order**: a table whose order places each listed record
after every record it links to. The engine holds no archetype, section, column or verb; the module
declares each.

### Shape

```yaml
traceability:
  row_order:
    - name: sequence-follows-needs
      from: [plan]                  # archetype, or a list of them
      section: Sequence             # the heading the table sits under (FR-050 section names)
      order_column: Order
      item_column: Part
      after: {edges: [needs], direction: outgoing, to: [part]}
      check: sequence-out-of-order
```

`after` is the link of [FR-107](./FR-107-field-limits.md), read from a listed record to each record that
must come before it. Both the listed records and the records they reach are documents of an archetype in
`to`; a link to any other archetype orders nothing.

### Reading the table

- Every table under the declared section with one `order_column` and one `item_column` is read, and their
  rows form one order. Column names compare without ASCII case. Other tables are ignored when at least
  one is read, except that a table with only one of the two columns is reported.
- An order is a whole number, zero or more, without a sign or a point. The numbers decide, not the
  position of the rows, and may have gaps.
- An item cell holds a document id, an `ix://` address, or a Markdown link to an address, an id or a
  relative `.md` path, with or without code or emphasis marks. A link's target decides, not its text. A link
  to a place in the same document (`#…`) is read as its text. A cell is one such reference and nothing
  else: two ids, two addresses, a web address, a path or a bare `.md` file name names no loaded document.
- A column header is read without code, emphasis or link marks.
- A line of the section that looks like a table row but belongs to no table (after a blank line or a line
  of text, or without a header) is reported, not read, and so is a row with text in more cells than its
  header. A line looks like a row when it begins or ends with a pipe, or splits into as many cells as the
  table above it. Fenced code and HTML comments hold no rows.

### Findings

For each `from` document that has the section, the engine SHALL report a `trace:<check>` finding, advisory
by default and at the line of the row where there is one, for:

- a listed record whose order is not higher than that of a listed record it links to. An equal number is
  not after. When the two depend on each other, directly or through others, the finding says so, because
  no order satisfies both;
- a record that a listed record links to, directly or through others, and the table omits, once for each
  omitted record;
- a dangling edge of `after` on a listed or omitted record, naming the target as authored;
- a record listed more than once, whatever its numbers;
- a row whose order is blank or not such a number, and a row whose item is blank, names no loaded document
  or names a document of an archetype outside `to`;
- a section with no table that has both columns, and one whose tables have no row;
- a line that looks like a row and is in no table, and a row with more cells than its header.

Two listed records without a link between them may share a number. A document without the section states
no order and yields nothing. A cycle among records no table lists is the concern of `acyclic_edges`
([FR-058](./FR-058-upward-trace-completeness.md)). A finding is reported by the member that holds the
`from` document; listed and reached records may be in another loaded member. Findings follow the order of
[FR-091](./FR-091-ordered-field-consistency.md).

### Load-time validation

An entry drops itself alone, named in the load failure, for a blank or duplicate `name`, an empty `from`,
a blank `section`, `order_column` or `item_column`, equal column names, an `after` without `edges`, `to`
or `direction`, an unknown `direction`, and a `check` that cannot form a severity key. Conflicts between
modules and archetypes that nothing declares are handled as FR-107 handles them.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-108-AC-1 | A plan whose order numbers place every part after the parts it needs yields no finding, with rows in any position and with two unrelated parts sharing a number. | Test |
| FR-108-AC-2 | A part ordered before, or with the same number as, a part it needs yields one finding naming both parts and both numbers at the row's line. | Test |
| FR-108-AC-3 | An omitted part that a listed part needs, directly or through another omitted part, yields one finding for each omitted part. | Test |
| FR-108-AC-4 | Parts that need each other, a part that needs itself, and a longer cycle each yield a finding whatever the numbers, stating that they depend on each other. | Test |
| FR-108-AC-5 | A part listed twice, a blank, signed, decimal or worded order, a blank item, an item that names nothing or a document of another archetype, and a dangling need each yield a finding. | Test |
| FR-108-AC-6 | An item written as an id, a code span, an `ix://` address, a link to an address and a link to a relative `.md` path names the same document. | Test |
| FR-108-AC-7 | A section with no table, with a table lacking a column, or with a table that has no row yields a finding; a document without the section yields none. | Test |
| FR-108-AC-8 | Each malformed entry listed under load-time validation drops only itself, naming it; an entry naming an archetype nothing declares reports `trace:undeclared-relation-vocabulary`. | Test |
| FR-108-AC-9 | An edge authored from the opposite end with the declared inverse label orders the two parts as the forward verb does, and a need in another loaded member is followed. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-108-CON-1 | The engine SHALL hold no archetype, section, column or verb for a row order; the manifest declares each. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-091](./FR-091-ordered-field-consistency.md), [FR-107](./FR-107-field-limits.md) (the
  link), [FR-058](./FR-058-upward-trace-completeness.md) (edge reading, declaration drops)
- **Downstream**: modules whose records list other records in an order to be followed
