---
id: FR-105
title: "Linked-record conditions: per-endpoint tests and validity on an evaluation date"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-058"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-096"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-084"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "traces_to"
---
# FR-105: Linked-record conditions: per-endpoint tests and validity on an evaluation date

Tracked by Linear PLAT-3195.

## Description

A required relation ([FR-058](./FR-058-upward-trace-completeness.md)) and a flow-rule step
([FR-096](./FR-096-flow-rules.md)) let the edge decide. A control that a person rejected, or whose
validity interval has ended or not started, still satisfies "every risk has a treatment". `to_where`
lists only accepted values, so it cannot leave out `status: rejected` while keeping records that state
no status. A flow condition tests one field over all reached records together, so it cannot ask that
the *same* control is both not rejected and in effect. Nothing compares a date with today.

quire-rs SHALL let a module attach **endpoint tests** to the far end of a required relation
(`to_require`) and to the documents a flow step reaches (`require`). Each test reads one top-level
frontmatter field of one endpoint. An endpoint counts only when it passes every test of its list. The
engine holds no field name and no value: the module declares both.

### Shape

```yaml
required_relations:
  - name: risk-has-treatment
    from: risk
    edges: [mitigates]
    to: []
    to_require:
      - {field: status, none_of: [rejected]}
      - {field: validity_interval, in_effect: true}
    direction: incoming
    check: untreated-risk

flow_rules:
  - name: threat-without-treatment
    subject: [threat]
    match: [...]
    unless_any:
      - path:
          - edge: mitigates
            direction: incoming
            to: [control]
            require:
              - {field: status, none_of: [rejected]}
              - {field: validity_interval, in_effect: true}
        field: id
        present: true
```

A test is a mapping of `field` and exactly one of:

| Key | Meaning |
|---|---|
| `none_of` | A non-empty list of non-blank strings, distinct after trim and ASCII case folding. The endpoint passes unless its field holds one of them |
| `in_effect` | `true`. The endpoint passes when its field states no interval, or states one that covers the whole evaluation date |

`to_require` and `require` are non-empty lists. Tests are applied in declared order and the first one
an endpoint fails is the one named.

### `none_of`

Comparison is trim plus ASCII case folding (FR-058-AC-14).

- Field absent: passes. A record that states no status still counts.
- A non-blank string: passes unless it equals an entry.
- A non-empty list of non-blank strings: passes unless a member equals an entry.
- Anything else (null, a blank string, an empty list, a list holding a non-string or blank member, a
  number, a boolean, a mapping): **excluded as unreadable**. A value the engine cannot read never
  passes silently.

### `in_effect`

- Field absent: passes. The record states no limit on its validity.
- Otherwise the value SHALL be a mapping with a `start` and an optional `end`, and no other key. Each
  is a string holding either a calendar date `YYYY-MM-DD`, read as 00:00:00 UTC of that day, or an
  RFC 3339 date-time with `Z` or a numeric UTC offset, fractional seconds allowed. `start` is
  inclusive and `end` exclusive.
- Excluded as unreadable: a value that is not a mapping, an empty mapping, a missing `start` (an `end`
  alone), a `start` or `end` that is null, blank, not a string, not a valid date (`2026-02-30`) or a
  date-time without an offset, any other key, and an `end` at or before `start` (an inverted or empty
  interval).
- On evaluation date `D` the interval is in effect when `start` is at or before `D` 00:00:00 UTC and,
  when `end` is stated, `end` is at or after `D+1` 00:00:00 UTC: it covers all of `D`.
  - `start` = `D` (a date) is in effect; `start` later on `D` (a date-time) is **not yet valid**.
  - `end` = `D` (a date) has **expired**; `end` = `D+1` is in effect on `D`.

### Evaluation date

The evaluation date is a UTC calendar day. A caller SHALL be able to supply it
(`Registry::with_evaluation_date`), so a test or a re-run of an old report is reproducible. When none is
supplied it is the current UTC day, read once for each validation, relation report or assurance export,
so one run never mixes two days. Where the target has no clock and no date is supplied, an `in_effect`
test excludes every endpoint that states the field, with the reason `no evaluation date`.

Every check, report and projection is then a pure function of the corpus, its modules and the
evaluation date ([NFR-006](../non-functional/NFR-006-determinism.md)).

### What an excluded endpoint does

- **Required relation.** An edge satisfies the relation only when its counterpart is of an accepted
  `to` kind, passes `to_where`, and passes every `to_require` test. A dangling edge never satisfies a
  relation that has `to_require`, whatever `to` says: it has no frontmatter to test. Several
  counterparts satisfy the relation when any one passes, or, when the relation has `every: true`
  ([FR-058](./FR-058-upward-trace-completeness.md)), when each one of a `to` kind does. A finding names each counterpart of an
  accepted kind that `to_require` excluded, with the field and the reason. The FR-084 row lists the
  same counterparts in `to_rejected` with a `reason`, its `linked` and `state` agree with the finding,
  and the FR-068 assurance projection reports the same availability.
- **Flow step.** A step keeps only the documents it reaches that pass every `require` test; the next
  step, or the condition's field test, reads only those. A denial names, under `excluded`, each
  document a `require` test removed while the rule was evaluated, with its archetype, field and reason,
  in the validation finding and in the flow report.

A relation without `to_require` and a step without `require` behave exactly as before.

### Load-time validation

A malformed `to_require` drops its relation alone, and a malformed `require` drops its flow rule
alone, naming the entry and the key (FR-058-AC-38): not a list, an empty list, a test that is not a
mapping, a key other than `field`, `none_of` and `in_effect`, a missing or blank `field`, both or
neither of `none_of` and `in_effect`, an empty `none_of` or one holding a blank, non-string or
duplicate entry, and `in_effect` other than `true`.

A flow step `require` field that no archetype in the step's `to` declares in its frontmatter schema
drops the rule, and so does a `none_of` value outside that field's `enum`, the lookup of FR-096. A
`to_require` `none_of` value outside the field's `enum` on the `to` archetypes (every loaded archetype
when `to: []`) drops the relation by the same lookup; a field no such archetype gives an `enum` leaves
its values unchecked. A field that any such archetype declares without an `enum` is free text and
its values are unchecked too, for `require` and `to_require` alike; an archetype that does not
declare the field does not count. A
`to_require` field that is neither a frontmatter property of an accepted `to` archetype (of any loaded
archetype when `to: []`) nor carried by any document of those kinds reports under
`trace:undeclared-relation-vocabulary`, as a dead `where` field does (FR-058-AC-22).

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-105-AC-1 | A relation with `to_require: [{field: status, none_of: [rejected]}]` reports a risk whose only treating control has `status: Rejected ` and names the control, `status` and the value; a control stating no `status`, or `status: approved`, satisfies it. | Test |
| FR-105-AC-2 | Under `none_of`, a counterpart whose field is null, blank, a number, a mapping, an empty list or a list holding a non-string is excluded as unreadable and named; a list holding `rejected` is excluded; a list holding only other values passes. | Test |
| FR-105-AC-3 | On evaluation date `D`, `in_effect` counts a counterpart with no interval, `start: D`, and `end: D+1`, and excludes one with `end: D` (expired), `start: D+1` (not yet valid), and a date-time `start` later on `D`; a date-time with an offset is compared in UTC. | Test |
| FR-105-AC-4 | `in_effect` excludes as unreadable, naming the reason, a value that is not a mapping, an empty mapping, an `end` with no `start`, a null `end`, an unknown key, an impossible date, a date-time without an offset, and an `end` at or before `start`. | Test |
| FR-105-AC-5 | A risk treated by one rejected control, one expired control and one good control is satisfied; with the good control removed it is reported naming both excluded controls with their reasons. | Test |
| FR-105-AC-6 | The same corpus validated with two supplied evaluation dates gives the result each date implies, identically on repeated runs; with no supplied date the evaluation date is the current UTC day. | Test |
| FR-105-AC-7 | A flow rule whose `unless_any` step to `control` carries `require` denies a threat whose only control is rejected or expired, naming the control under `excluded` in the finding and the flow report, and does not deny a threat with a control that passes. | Test |
| FR-105-AC-8 | Each malformed `to_require` and `require` listed under load-time validation drops only its relation or rule, naming it and the key; a flow `require` field no step `to` archetype declares, or a `none_of` value outside its enum, drops the rule; a `to_require` `none_of` value outside its enum drops the relation. | Test |
| FR-105-AC-9 | A relation whose `to_require` field no accepted archetype declares and no counterpart-kind document carries reports `trace:undeclared-relation-vocabulary` naming the relation and the field. | Test |
| FR-105-AC-10 | A dangling edge never satisfies a relation with `to_require`, even with `to: []`; the FR-084 row of an excluded-only risk is `uncovered`, lists no link, lists the counterpart in `to_rejected` with its reason, and the assurance projection reports it `Missing`. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-105-CON-1 | The engine SHALL hold no frontmatter field name or value for `to_require` or `require`; the manifest declares both. | Design | Inspection |
| FR-105-CON-2 | The evaluation date SHALL be the only input beyond the corpus and its modules that a check, report or projection reads. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-058](./FR-058-upward-trace-completeness.md) (required relations, `to_where`),
  [FR-096](./FR-096-flow-rules.md) (flow steps, the enum lookup)
- **Downstream**: modules that state treatment of a risk or threat by a control, which declare
  `to_require` and `require` over their control's `status` and `validity_interval`; the `quire-cli`
  surface that lets a user supply the evaluation date
