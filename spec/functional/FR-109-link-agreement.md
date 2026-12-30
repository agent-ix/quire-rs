---
id: FR-109
title: "Link agreement: the records a record links to concern the same record it does, or must not"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-107"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-057"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-058"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-108"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "traces_to"
---
# FR-109: Link agreement: the records a record links to concern the same record it does, or must not

Tracked by Linear PLAT-3233.

## Description

[FR-107](./FR-107-field-limits.md) compares a record with the limit on a record it links to. Nothing says
the linked record is the right one: a trial of one device can link to the allowance of another device
whose limit is looser, and every declared check passes.

quire-rs SHALL let a module declare a **link agreement**: a record names a subject, and each record it
reaches through a second link must name that same subject. The opposite can be asked too: two linked
records must not name one subject, as when a spare must not be stored where the part it replaces is. The
engine holds no archetype, verb, section or column; the module declares each.

### Shape

```yaml
traceability:
  link_agreement:
    - name: allowance-is-for-the-tried-device
      from: [trial]                 # archetype, or a list of them
      where: {field: outcome, values: [good]}   # optional, the FR-058 selector
      subject: {edges: [tries], direction: outgoing, to: [device]}
      link: {edges: [measured_by], direction: outgoing, to: [allowance]}
      reaches: {edges: [allowance_for], direction: outgoing, to: [device]}
      check: trial-of-another-device
    - name: spare-is-stored-elsewhere
      from: [device]
      subject: {edges: [stored_at], direction: outgoing, to: [site]}
      link:                         # one link, or a list of two steps
        - {edges: [needs], direction: outgoing, to: [part]}
        - {edges: [spare_for], direction: incoming, to: [device]}
      reaches: {edges: [stored_at], direction: outgoing, to: [site]}
      rule: different               # same (the default) or different
      check: spare-beside-its-device
    - name: procedure-covers-the-tried-device
      from: [trial]
      subject: {edges: [tries], direction: outgoing, to: [device]}
      link: {edges: [follows], direction: outgoing, to: [procedure]}
      lists: {section: Sequence, item_column: Device}
      check: trial-of-another-device
```

| Key | Meaning |
|---|---|
| `name`, `from`, `where`, `check` | As in FR-107 |
| `subject` | The link from the `from` document to the one record it concerns |
| `link` | The link from the `from` document to the records compared with it: one link of FR-107, or a list of one or two, the second followed from each record that the first reaches |
| `reaches` | The link from a linked record to the records it concerns |
| `lists` | Instead of `reaches`: a table of the linked record whose `item_column` names the records it concerns |
| `rule` | `same`, the default: each linked record must name the subject. `different`: none may |

`subject`, `link` and `reaches` are the link of FR-107. Exactly one of `reaches` and `lists` is declared.
A `lists` table is one under `section` with one `item_column`, and its cells are read as
[FR-108](./FR-108-row-order.md) reads an item cell, its headers and the lines outside its tables; a cell names a record of an archetype in the `to` of
`subject`.

Under `same` a linked record **agrees** when the subject is among the records it reaches or lists. It may
name others as well, as a procedure for several devices does; a module that wants exactly one says so in
its schema.

Under `different` a linked record **agrees** unless it names a record that `subject` reaches. `subject`
may then reach several records. A second step can lead back to the `from` document, which is not compared
with itself.

### Findings under `same`

For each selected document the engine SHALL report a `trace:<check>` finding, advisory by default, for:

- a `subject` that reaches no record, or more than one, naming those it reaches. More than one is
  ambiguous, and no linked record is then compared;
- a `link` that reaches no record at its last step;
- each linked record that names other subjects only, naming the linked record, the subject it lacks and
  the ones it names;
- each linked record that names no subject, which includes a `lists` section or table that is not there;
- each dangling edge of `subject`, of a step of `link`, and of `reaches` on a linked record, naming the
  target as authored, and each `lists` cell that names no loaded document. These are reported also when
  the linked record agrees;
- each part of a linked record's `lists` section that is not read: a line that looks like a row and is in
  no table, a row with more cells than its header, and a table with more than one `item_column`.

A selected document is therefore either compared with every record it links to or reported.

### Findings under `different`

For each selected document the engine SHALL report a `trace:<check>` finding, advisory by default, for:

- each linked record that names a record `subject` also reaches, naming the linked record, the records it
  was reached through and each shared record;
- each dangling edge and each part of a `lists` section that is not read, as under `same`: a record that
  is not loaded or not read cannot be compared.

A `subject` or a `link` that reaches nothing, and a linked record that names nothing, share nothing, so
they yield no finding. A module that requires the link declares it as a `required_relations` entry
([FR-058](./FR-058-upward-trace-completeness.md)).

### Both rules

An edge to an archetype outside `to` reaches nothing. A finding names the records a linked record was
reached through when `link` has two steps, and one record reached through several is one linked record. A
record that states no `id` is named by its uuid, or by its path when it has none. A finding is reported by the member that holds the `from` document; the other records may be in another
loaded member. Findings follow the order of [FR-091](./FR-091-ordered-field-consistency.md).

### Load-time validation

An entry drops itself alone, named in the load failure, for a blank or duplicate `name`, an empty `from`,
a link without `edges`, `to` or `direction`, an unknown `direction` or `rule`, a `link` of no step or of
more than two, both or neither of `reaches` and `lists`, a `reaches` whose `to` shares no archetype with
the `to` of `subject` (no record could name one subject), a blank `section` or `item_column`, an invalid
`where`, and a `check` that cannot form a severity key. Conflicts between modules and names that nothing
declares are handled as FR-107 handles them.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-109-AC-1 | A trial whose allowance is for the tried device yields no finding; one whose allowance is for another device yields one finding naming the trial, the allowance and both devices; one that `where` does not select yields none. | Test |
| FR-109-AC-2 | A trial with no device, two devices, a dangling device, no allowance or a dangling allowance yields a finding for each; two edges to one device are one device. | Test |
| FR-109-AC-3 | A linked allowance that is for no device, or for a device that is not loaded, yields a finding; one that is for the tried device and for a device that is not loaded yields a finding naming the latter only. | Test |
| FR-109-AC-4 | Of two linked allowances, only the one for another device yields a finding; an allowance for the tried device and one more yields none. | Test |
| FR-109-AC-5 | With `lists`, a procedure whose table names the tried device in any form FR-108 reads yields none; one that names only others, has no such section, no table with the column or no row, or names an unknown record yields a finding. | Test |
| FR-109-AC-6 | Each malformed entry listed under load-time validation drops only itself, naming it; two modules declaring one name with different bodies drop both; an entry naming an archetype nothing declares reports `trace:undeclared-relation-vocabulary`. | Test |
| FR-109-AC-7 | A subject and a linked record in another loaded member are compared, an edge authored from the opposite end with the declared inverse label is read, and the severity is tunable per `check`. | Test |
| FR-109-AC-8 | With `rule: different`, a device whose spare, reached through the part it needs, is stored at the same site yields one finding naming the device, the spare, the part and the site; one whose spare is stored elsewhere yields none. Of several sites and spares, each spare with a shared site yields one finding naming the shared sites only, and a spare reached through two parts yields one finding. | Test |
| FR-109-AC-9 | With `rule: different`, a device with no part, no spare or no site, and a spare with no site, yield no finding; a dangling edge of `subject`, of either step of `link` or of `reaches` yields a finding naming its target; a device that is its own spare is not compared with itself. | Test |
| FR-109-AC-10 | With `rule: same`, a `link` of two steps compares the records at its last step and reports a document from which the last step reaches none; `link` written as a list of one link gives the findings of that link. | Test |
| FR-109-AC-11 | An entry with an empty `link`, one of three steps, a step without `edges`, a null `rule` or an unknown one drops only itself, naming it; a step naming an archetype nothing declares reports `trace:undeclared-relation-vocabulary`; an unknown key in a step refuses the module, naming the key. | Test |
| FR-109-AC-12 | Two devices that need one part are each compared with every spare of that part, and a dangling spare of the part yields a finding for each of the two. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-109-CON-1 | The engine SHALL hold no archetype, verb, section or column for a link agreement; the manifest declares each. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-107](./FR-107-field-limits.md) (the link), [FR-108](./FR-108-row-order.md) (item cells),
  [FR-058](./FR-058-upward-trace-completeness.md) (edge reading, `where`, declaration drops)
- **Downstream**: modules whose records link to several records about one subject
