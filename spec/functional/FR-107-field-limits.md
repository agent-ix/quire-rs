---
id: FR-107
title: "Field limits: a stated amount or time held to a limit on the same or a linked record"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-091"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-057"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-058"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-105"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "traces_to"
---
# FR-107: Field limits: a stated amount or time held to a limit on the same or a linked record

Tracked by Linear PLAT-3233.

## Description

[FR-091](./FR-091-ordered-field-consistency.md) compares two values by their position in an `enum`. It
cannot say that a measured 300 minutes is above the 240 minutes a linked record allows, or that a
validity ends later than a test's end plus the interval between tests. A record can then state that it
passed while it missed its limit.

quire-rs SHALL let a module declare **field limits**: a field of a record that must not exceed a limit
stated on the same record or on a record it links to. The engine holds no archetype, field, verb or
value; the module declares each. A limit reports and never writes.

### Shape

```yaml
traceability:
  field_limits:
    - name: probe-duration-within-allowance
      from: [probe]                         # archetype, or a list of them
      where: {field: outcome, values: [good]}   # optional, the FR-058 selector
      field: measured_minutes
      link: {edges: [measured_by], direction: outgoing, to: [allowance]}
      at_most: {amount: allowed_minutes}    # read from the linked record
      check: probe-over-allowance
    - name: probe-validity-within-interval
      from: [probe]
      field: validity_interval.end
      link: {edges: [measured_by], direction: outgoing, to: [allowance]}
      at_most: {time: ended, plus: interval_days, unit: days}
      check: probe-valid-too-long
    - name: probe-starts-before-it-ends
      from: [probe]
      field: started
      at_most: {time: ended}
      check: probe-clock-order
```

| Key | Meaning |
|---|---|
| `name` | Entry name, distinct within the module |
| `from` | Archetypes whose documents are checked |
| `where` | Optional [FR-058](./FR-058-upward-trace-completeness.md) selector. A document it does not select is not checked |
| `field` | The field of the `from` document that is held to the limit |
| `link` | Optional. `edges`, `direction` (`incoming` or `outgoing`, from the `from` document) and `to`, read as FR-091 reads a hop. Without `link` the limit is read from the `from` document itself |
| `at_most` | The limit, one of the three forms below |
| `check` | The token of the `trace:<check>` finding ([FR-057](./FR-057-corpus-check-severity.md)) |

| `at_most` | Limit | `field` is |
|---|---|---|
| `{amount: K}` | The amount `K` of the linked record (of the `from` document without `link`) | An amount |
| `{time: T}` | The time `T` of the `from` document. Not allowed with `link` | A time |
| `{time: T, plus: K, unit: U}` | The time `T` of the `from` document plus the amount `K` of the linked record (of the `from` document without `link`), counted in `U`: `minutes`, `hours` or `days` | A time |

A field name is a top-level frontmatter key, or `key.member` for one member of a mapping. A key that
itself holds a dot cannot be named.

### Reading a value

- An **amount** is a whole number, zero or more. A decimal, a negative number, a quoted number and a
  number with a unit in it (`4h`) are unreadable. The two amounts compared are in the same unit; the
  module's field names say which, and the engine converts none.
- A **time** is a string holding a calendar date (00:00:00 UTC of that day) or an RFC 3339 date-time
  with `Z` or a numeric offset, as [FR-105](./FR-105-linked-record-conditions.md) reads one. Times are
  compared as instants, so two offsets of one instant are equal. A day is 24 hours.
- A field that is absent, null, blank or an empty collection is **not stated**.

### Findings

The limit is inclusive: a value equal to it is within it. For each checked document the engine SHALL
report a `trace:<check>` finding, advisory by default, for:

- each linked record whose limit the value exceeds, naming the document, the linked record, the fields
  and the values;
- each value the comparison needs, on either record, that is not stated or is unreadable, naming the
  record and the field;
- a `link` that reaches no document of a `to` archetype;
- each edge of `link` that is dangling, naming the target as authored.

A document that is selected is therefore either compared with every record it links to or reported. A
document of an archetype outside `to` is not a limit, and several edges between the same two documents
are one link (FR-091). A finding is reported by the member that holds the `from` document; the linked
record may be in another loaded member. Findings follow the order of FR-091.

### Load-time validation

An entry that cannot be executed drops itself alone and is named in the load failure (FR-058-AC-38): a
blank or duplicate `name`, an empty `from`, a blank `field`, a field name of more than two parts or with
a blank part, a `link` with no `edges`, `to` or `direction`, an unknown `direction` or `unit`, an
`at_most` that is none of the three forms, `{time: T}` with a `link`, an invalid `where`, and a `check`
that cannot form a severity key. Entries of one name that two modules declare with different bodies are
all dropped; identical ones are one entry. An archetype no loaded module declares, or a field that no
named archetype's frontmatter schema has and none of its documents carries, reports under
`trace:undeclared-relation-vocabulary` naming the entry, as FR-091 does.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-107-AC-1 | A `probe` selected by `where` with a measure above the linked amount yields one finding naming both records, both fields and both values; one with a measure equal to it, below it, or zero against a zero limit yields none; one that `where` does not select yields none. | Test |
| FR-107-AC-2 | A selected document whose measure, or whose linked record's limit, is absent, null, blank, negative, decimal, quoted or `4h` yields a finding naming that record and field. | Test |
| FR-107-AC-3 | A selected document with no edge of `link`, only an edge to another archetype, or a dangling edge yields a finding; a dangling edge beside a satisfied link is still reported. | Test |
| FR-107-AC-4 | A document linked to two records yields a finding only for the one whose limit it exceeds; the same link authored twice or from both ends yields one finding. | Test |
| FR-107-AC-5 | With `{time: ended, plus: interval_days, unit: days}`, a time equal to `ended` plus the interval yields none and one a second later yields a finding stating the limit; the comparison is by instant across UTC offsets, a leap day and a year end. | Test |
| FR-107-AC-6 | A time without an offset, an impossible date, a member read from a value that is not a mapping, and an interval too large to add each yield a finding naming the field. | Test |
| FR-107-AC-7 | With `{time: ended}` and no `link`, a `started` after `ended` yields a finding and one equal to it yields none. | Test |
| FR-107-AC-8 | Each malformed entry listed under load-time validation drops only itself, naming it; two modules declaring one name with different bodies drop both, and identical bodies are one entry. | Test |
| FR-107-AC-9 | An entry naming an archetype or a field nothing has reports `trace:undeclared-relation-vocabulary` naming the entry. | Test |
| FR-107-AC-10 | Findings are advisory by default and tunable per `check` through the FR-057 registry; a linked record in another loaded member is compared, and one in a member that is not loaded is reported as dangling. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-107-CON-1 | The engine SHALL hold no archetype, field, verb or value for a field limit; the manifest declares each. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-091](./FR-091-ordered-field-consistency.md) (hops, liveness, finding order),
  [FR-058](./FR-058-upward-trace-completeness.md) (`where`, declaration drops),
  [FR-105](./FR-105-linked-record-conditions.md) (the reading of a time)
- **Downstream**: modules whose records state a measured result and link to the record that sets its limit
