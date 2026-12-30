---
id: FR-084
title: "Two-way relation coverage report"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-058"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-050"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-069"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-085"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-096"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "implements"
    cardinality: "1:1"
---
# FR-084: Two-way relation coverage report

## Description

[FR-058](./FR-058-upward-trace-completeness.md) reports a document that lacks a required edge as an
advisory finding. A finding list names the gaps and nothing else: it does not show what covers the
documents that pass, and it does not say whether that cover is verified. This FR adds a **report**
over the same declarations: one row per obliged document, listing what is linked to it and how well
that is verified.

`quire-rs` SHALL produce this report for any loaded corpus and any set of declared relations,
including none: a corpus whose modules declare no relation and no `flow_rules` yields `{"relations": []}`. The caller supplies
one input (repository root and `coverage_matrix`) per corpus member; any other number is an error.
The report is a function of the loaded corpus, the module's `traceability.required_relations`, and
the `coverage_matrix` of [FR-050](./FR-050-declarative-coverage-computation.md). It adds no
declaration, no walk and no second graph.

### One report, both directions

Each declared relation yields a **row set**: one row for every document the relation obliges, which
is the FR-058 selection (`from` kind, then `where`, then `exclude`). Because a relation carries a
`direction`, the two views the safety and security chains need are two declarations over the same
verb, read from opposite ends, and the engine tells them apart by nothing but the declaration:

- a relation with `direction: incoming` over a risk-bearing kind gives the **forward view**: each
  such document with the documents that point at it;
- a relation with `direction: outgoing` and a `where` selector over a requirement kind gives the
  **reverse view**: each selected requirement with the documents it points at. A selected
  requirement with none is a **gap**.

The engine holds no archetype, verb, field or value belonging to either chain
([FR-058](./FR-058-upward-trace-completeness.md)-CON-2 and CON-3 apply unchanged).

### The row

A row carries:

| Field | Meaning |
|---|---|
| `relation` | The declaration's `name` |
| `check` | The declaration's `check` token, so a consumer can tell `unmitigated-hazard` from `uncontrolled-threat` without knowing either word |
| `direction` | The declaration's `direction` |
| `document` | The obliged document: `id`, `path`, `archetype`, and `repo` when its corpus member declares an identity ([FR-085](./FR-085-cross-repository-edge-resolution.md)) |
| `selector` | Present only when the declaration has `where`: the `field` and the document's value as authored |
| `state` | `uncovered` or `covered` |
| `verification` | The aggregate verification status of the row, below |
| `linked` | The documents on the other end of an accepted edge, ordered by repo, then id |
| `dangling` | Accepted-verb edges whose target is absent, each naming the reference as authored |
| `kind_mismatch` | Accepted-verb edges whose target resolved to an archetype outside `to`, each naming the target and its archetype; empty for a relation with `every: true`, which such an edge does not concern |
| `to_rejected` | Present only when a relation's `to_where` rejected, or a `to_require` test excluded ([FR-105](./FR-105-linked-record-conditions.md)), a counterpart of an accepted kind: each names the counterpart, the field and its value as authored, and for a `to_require` exclusion the reason |

A `linked` entry carries the document's `id`, `path`, `archetype`, `repo` when present, the accepted
verb, and its own `verification`.

`state` follows FR-058 satisfaction exactly: a row is `covered` when the relation is satisfied for
the document and `uncovered` otherwise, so the report and the FR-058 finding always agree. For a
relation with a non-empty `to`, only edges to a loaded target of an accepted archetype satisfy it,
so a `dangling` or `kind_mismatch` entry never makes the row covered. For a relation with
`to: []` the verb alone is the contract ([FR-058](./FR-058-upward-trace-completeness.md)), so an
accepted-verb edge whose target is absent satisfies it: the row is `covered`, and the edge is listed
in `linked` with `"resolution": "dangling"`, the reference as authored, and `verification`
`not-tracked`. The same edge is also listed in `dangling`, so the reader sees that it points at
nothing loaded. A `linked` entry for a resolved target carries `"resolution": "resolved"`.

### Carried record values and the reverse view (PLAT-1441)

A relation MAY declare `record_keys` ([FR-058](./FR-058-upward-trace-completeness.md)), an
allow-list of record key names. For such a relation:

- The engine SHALL serialize `record` on the obliged `document` and on each resolved `linked`
  entry as a JSON object holding only the keys in `record_keys` that the document's composed
  semantic record ([FR-069](./FR-069-semantic-module-contract-at-load.md)) states, with each
  value as extracted. The document's archetype, and so its `data_schema` and semantic module, is
  the one named by its concept `type` (the `archetype` field above); a differing `object` field
  does not select another.
- The engine SHALL NOT serialize any record key outside `record_keys`, whatever the record holds,
  and SHALL NOT default, derive or fill a selected key the document did not state.
- The engine SHALL order the keys of `record` lexicographically by key name, regardless of the
  order of `record_keys` or of authoring.
- The engine SHALL omit `record` (the key, not an empty object) when no selected key is stated,
  when the document's archetype has no resolved `data_schema`, or when record validation of the
  document fails (any `semantic.record-invalid` or `semantic.duplicate-record-key` error).
- A `dangling` `linked` entry has no document and carries no `record`.

A relation without `record_keys` serializes no `record` at all. The engine names no key: the
module declares each one, for example the single key of a classification that a consumer
needs, so a consumer-facing report can exclude every other key of the same record by
declaration.

The two directions over one verb give the connection-to-classification and the
classification-to-connection views from two declarations, with no new
declaration kind:

- a relation `from: <connection kind>, direction: outgoing` has one row per
  connection and, in `linked`, each classification it points at with that
  classification's selected `record`;
- a relation `from: <classification kind>, direction: incoming` over the same
  verb has one row per classification and, in `linked`, each connection that
  points at it, ordered by repo then id.

A classification pointed at by no connection is an `uncovered` row of the second
relation; the two views are built from the same edges, so each pairing appears
in both. The engine holds no connection, classification or category name.

### Verification status comes from the matrix

The verification status of a document is read from its `requirements[]` entry in the
`coverage_matrix` ([FR-050-AC-48](./FR-050-declarative-coverage-computation.md)); the report
computes no second notion of tested. A criterion is **backed** when its computed `status`
([FR-050-AC-49](./FR-050-declarative-coverage-computation.md)) is `tagged` or `qualified-record`. A
criterion with status `retired` is not counted. A criterion with status `method-without-symbol` is
**not measured**: its declared method (inspection, analysis) mints no source symbol, so the matrix
cannot evidence it by a tag, and counting it as unbacked would leave a requirement verified by
inspection permanently `unverified`. Such a criterion is excluded from the denominator, and a
document whose only non-retired criteria are not measured is `not-tracked`. Every document entry, including the obliged document, carries the counts `backed`, `unbacked` and
`not_measured`, so exclusion is visible. The report
claims verification by tag or record only. The document's status is:

| Status | Condition |
|---|---|
| `verified` | At least one measured criterion, and every one is backed |
| `partial` | At least one backed and at least one measured criterion not backed |
| `unverified` | At least one measured criterion, none backed |
| `not-tracked` | No `requirements[]` entry for the document, or an entry with no non-retired measured criterion |

A row's aggregate `verification` is computed over its **tracked** documents: the obliged document
and every `linked` document whose status is not `not-tracked`. It is `verified` when all are
`verified`, `unverified` when none is `verified` or `partial`, `partial` otherwise, and
`not-tracked` when no document is tracked. The aggregate is the same rule for both views: in the
forward view the tracked documents are the mitigating requirements, and in the reverse view the
obliged requirement itself, since a risk-bearing document carries no criteria.

A module declaring no `obligations:` source has no `coverage_matrix` ([FR-050-AC-51](./FR-050-declarative-coverage-computation.md));
every status is then `not-tracked` and the report is still produced.

### Serialization

The report serializes as JSON with the keys in this order: `{"relations": [...]}`, followed by `"flow"`
only when a loaded module declares `flow_rules` (see "The flow section"). Each relation is
`{"name", "check", "direction", "summary", "rows"}`. `summary` is `{"rows": n, "state": {"uncovered": n,
"covered": n}, "verification": {"verified": n, "partial": n, "unverified": n, "not-tracked": n}}`, every
count present even at zero. Each row is `{"relation", "check", "direction", "document", "selector",
"state", "verification", "linked", "dangling", "kind_mismatch"}` with `selector` omitted when the
declaration has no `where`, and `selector` is `{"field": F, "value": V}` with `V` the document's
value exactly as authored. The shapes of the remaining objects are:

- **Document** (the obliged `document` and a resolved `linked` entry): `{"id", "path", "archetype",
  "repo", "verification", "criteria"}` with `repo` omitted when the member has no identity,
  `archetype` omitted when the document has no `type`, and
  `verification` and `criteria` present for the obliged document and for every linked document alike,
  and `"record"` (a JSON object of the selected keys) present only as the section above states, after `criteria`.
  `criteria` is `{"backed": n, "unbacked": n, "not_measured": n}` and is always present, with zero
  counts and `verification` `not-tracked` for a document with no matrix entry. The obliged document
  carries them so a reverse-view row's status is visible on the row.
- **`linked` entry**: a document plus `"verb"` and `"resolution"` (`"resolved"`). A linked entry for
  an edge whose target is absent (relations with `to: []`) has the shape `{"reference", "verb",
  "resolution", "verification", "criteria"}` with `resolution` `"dangling"`, `reference` the target
  exactly as authored, `verification` `not-tracked` and zero `criteria`; it has no `id`, `path`,
  `archetype` or `repo`.
- **`dangling` entry**: `{"reference", "verb"}`, `reference` the target as authored.
- **`kind_mismatch` entry**: `{"id", "repo", "archetype", "verb", "accepted"}` with `repo` omitted
  when the member has no identity, `archetype` omitted when the target has no `type`, and `accepted` the relation's `to` as declared.
- **`to_rejected` entry**: `{"id", "repo", "field", "value", "reason"}` with `repo` omitted when the member has no identity, `value` omitted when the counterpart has no value for `field`, and `reason` present only for a `to_require` exclusion ([FR-105](./FR-105-linked-record-conditions.md)); the key is emitted on a row only when non-empty, after `kind_mismatch`, its entries from both causes ordered together by repo then id.

Ordering inside a row: `linked` resolved entries by repo then id, followed by dangling
entries by `reference` then `verb`; `dangling` by `reference` then `verb`; `kind_mismatch` by repo,
id, then `verb`. Absent `repo` sorts before any identity. Arrays are always present, empty when empty.
No other key is emitted, and no timestamp, path outside the corpus, or run-specific value appears.

### Selecting and ordering

The report covers every declared relation unless a caller names relations, in which case it covers
exactly those, and naming a relation no module declares is an error naming it. Rows are ordered by
relation in declaration order, then by repo, document path and id. Output is identical across runs
over one corpus ([NFR-006](../non-functional/NFR-006-determinism.md)).

### The flow section

When a loaded module declares `flow_rules`, the relations report gains a **flow section**: a second
top-level key `"flow"`, placed after `"relations"`, whose value is the `quire.flow-report/v1` document of
[FR-096](./FR-096-flow-rules.md), built over the same loaded corpus and resolved edges and serialized
unaltered. When no module declares `flow_rules` the key is absent and the report is byte-identical to
one produced without this section. The section is not a row set: it reports `flow_rules` denials and
facts, and FR-096 defines its shape. The `relations` array above is unchanged by it. The section is
the same document the `quire-cli` `--flow` mode renders alone (quire-cli FR-044), so a consumer reads
one shape from either.

### Report, not verdict

The report states what is linked and verified. It carries a `summary` per relation: row count and
the count in each `state` and `verification`. Whether a gap blocks anything is policy for the
consumer, and the engine writes nothing back to any document.

> **CR-412 note:** "including none" was added to the first sentence of the Description. The original text said the report is produced for "any set of declared relations" without saying what an empty set yields; the first implementation raised an error for it, which review found to be an unstated behaviour. The report is `{"relations": []}` for no relations, and FR-084-AC-18 pins it.
>
> **CR-413 note:** The Serialization section now omits `archetype` for a document with no `type`, in a document and in a `kind_mismatch` entry. The original text did not define the untyped case, and the implementation had serialized an empty string.
>
> **CR-414 note:** FR-084-AC-18 was added with CR-412: a corpus whose modules declare no relation yields `{"relations": []}`.
>
> **CR-415 note:** FR-084-AC-19 and the sentence on one input per corpus member were added: the engine indexes its per-member inputs by corpus member, so a count that differs is an error rather than undefined behaviour.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-084-AC-1 | Given a relation `from: K, edges: [e], direction: incoming` and three `K` documents, one with no incoming `e` edge, one with an incoming `e` edge from a document with all criteria tagged, one with an incoming `e` edge from a document with no criteria tagged, the report has three rows: the first `uncovered`, the second `covered` and `verified`, the third `covered` and `unverified`. | Test |
| FR-084-AC-2 | A row's `linked` lists each accepted-edge counterpart with its archetype and its own `verification`, ordered by repo then id, and a counterpart reached by a verb outside `edges` is not listed. | Test |
| FR-084-AC-3 | Given a relation `from: R, where: {field: F, values: [V]}, edges: [e], to: [K], direction: outgoing`, a `R` document with `F: V` and no `e` edge to a `K` document is a row with `state: uncovered` (a gap), one with an edge is `covered`, and a `R` document whose `F` is outside `values` or absent has no row. | Test |
| FR-084-AC-4 | A row from a relation with `where` carries `selector` with the field and the document's value as authored; a row from a relation without `where` has no `selector` key. | Test |
| FR-084-AC-5 | Document verification is derived from the `coverage_matrix` criteria: all measured criteria `tagged`, `gated` or `qualified-record` gives `verified`; a mix gives `partial`; none backed (`untagged`, `tagged-by-ignored-test`, `inspection-record`) gives `unverified`; a retired or `method-without-symbol` criterion is not measured; a document with no measured criterion gives `not-tracked`. | Test |
| FR-084-AC-6 | A hazard-like row linked only to documents with status `not-tracked` is `covered` with `verification: not-tracked`; a row linked to one `verified` and one `unverified` document is `partial`; the aggregate ignores `not-tracked` documents when any tracked document exists. | Test |
| FR-084-AC-7 | In the reverse view the row aggregate is that of the obliged requirement itself when its linked documents are `not-tracked`, so a classified requirement with a tagged criterion and a linked risk document is `covered` and `verified`. | Test |
| FR-084-AC-8 | A module declaring no `obligations:` source yields rows with every `verification` equal to `not-tracked`, and the report is produced without error. | Test |
| FR-084-AC-9 | Naming a relation that no loaded module declares is an error naming the relation and produces no report; naming a declared relation produces rows for it alone. | Test |
| FR-084-AC-10 | A relation selecting zero documents yields a `summary` with zero rows rather than an absent relation, so an empty selection is distinguishable from an unreported relation. | Test |
| FR-084-AC-11 | The `summary` of each relation counts its rows by `state` and by `verification`, and the counts sum to the row count. | Test |
| FR-084-AC-12 | Two runs over one corpus produce byte-identical reports in the serialization above, ordered by relation declaration order, then repo, path and id ([NFR-006](../non-functional/NFR-006-determinism.md)); the keys appear in the stated order, `selector` holds the value as authored, and `summary` carries every count including zeros. | Test |
| FR-084-AC-13 | Running the report leaves every document byte-identical and raises no FR-058 finding or severity that the same corpus does not already raise without it. | Test |
| FR-084-AC-14 | Over a fixture whose relation, kind, verb and field names are all unrelated to hazards or threats, the report is complete and correct. | Test |
| FR-084-AC-15 | A criterion with status `method-without-symbol` is excluded from the denominator and counted in `not_measured`: a document with one `tagged` and one `method-without-symbol` criterion is `verified`, a document whose only non-retired criterion is `method-without-symbol` is `not-tracked`, and a document with one `untagged` and one `method-without-symbol` criterion is `unverified`. | Test |
| FR-084-AC-16 | For a relation with `to: []`, a document whose only accepted-verb edge targets an absent document is `covered`, lists that edge in `linked` with `resolution` `dangling` and in `dangling`, and FR-058 raises no finding for it; for a relation with a non-empty `to` the same edge leaves the row `uncovered`, in `dangling` only, and FR-058 reports the document. | Test |
| FR-084-AC-17 | The engine source contains no hazard, threat, mitigation or safety-classification name ([FR-058](./FR-058-upward-trace-completeness.md)-CON-2). | Inspection |
| FR-084-AC-18 | When no loaded module declares a `required_relations` entry or `flow_rules`, the report is produced and serializes as `{"relations": []}`. | Test |
| FR-084-AC-19 | Supplying a number of member inputs different from the corpus's member count is an error naming both counts, and no report is produced. | Test |
| FR-084-AC-20 | Given a relation with `record_keys: [cats]` and connection documents pointing by one verb at classification documents, one of which states `cats: ["a","b"]`, the outgoing relation's `linked` entry for it carries `record` equal to `{"cats": ["a","b"]}` in authored list order. | Test |
| FR-084-AC-21 | In the AC-20 corpus, a classification whose record states no `cats` has no `record` key in its `linked` entry (neither `{}` nor `"cats": []`), and the `record` of a classification with an empty record is likewise absent. | Test |
| FR-084-AC-22 | In the AC-20 corpus, a classification record that states both `cats` and an unselected key `lvl` serializes `record` holding `cats` only: `lvl` appears nowhere in the report, in a `linked` entry or in the obliged `document`, as a key or in any nested value. | Test |
| FR-084-AC-23 | Backing `agent-ix/spec-objects-architecture` FR-013: with a relation declaring `record_keys: [regulatedCategories]` over a data-classification record that states `level: restricted` and `regulatedCategories: [health]`, the report holds the `regulatedCategories` list and contains no `level` key at any depth. A second classification stating only `level` has no `record` in its entry. | Test |
| FR-084-AC-24 | `record` is omitted for a document whose archetype has no resolved `data_schema`, for a document whose record fails validation (an enum violation, and a `semantic.duplicate-record-key`), and for a `dangling` `linked` entry, while a valid document of the same relation keeps its selected keys. | Test |
| FR-084-AC-25 | With `record_keys: [zeta, alpha]` and a document stating `zeta` before `alpha`, `record` serializes `alpha` then `zeta`; two runs of the report are byte-identical. | Test |
| FR-084-AC-26 | A relation without `record_keys` serializes no `record` on any entry, and its output is byte-identical to the report produced before this requirement. | Test |
| FR-084-AC-27 | In every document entry that carries `record`, the `record` key follows `criteria`. | Test |
| FR-084-AC-28 | Over the AC-20 corpus, the incoming relation over the same verb has one row per classification whose `linked` lists its connections by repo then id; a classification no connection points at is an `uncovered` row; every connection-to-classification pairing of the outgoing relation appears as the converse pairing here. | Test |
| FR-084-AC-29 | The engine source names none of `regulatedCategories`, `health`, `personal` or `financial` as a key, value or special case, and AC-20..AC-22 and AC-24..AC-28 pass with a fixture using none of them. | Inspection |
| FR-084-AC-30 | A document's carried `record` and `data_schema` come from the archetype named by its concept `type`, never by its `object` field: a `Classification` document stating `object: Connection` carries its selected `cats` from the `Classification` schema, while a `Connection` document (no `data_schema`) stating `object: Classification` carries no `record`. | Test |
| FR-084-AC-31 | A corpus that also declares `flow_rules` yields a `relations` array byte-identical to the same corpus without them, and a second top-level key `flow` after `relations` whose value is the FR-096 `quire.flow-report/v1` document and holds no `required_relations` row; a corpus declaring no `flow_rules` serializes with no `flow` key, byte-identical to a build without this section. | Test |
| FR-084-AC-35 | (PLAT-2901) The report and the FR-086 join carry a top-level key `repeated_keys` with each repeated frontmatter key of the corpus, its path, line, first line and the identity of its member in `repo`, because the first value, such as a list of relationships, is in no row; without one the key is absent. | Test |
| FR-084-AC-32 | A row of a relation with `to_where` whose obliged document has an accepted-kind counterpart that `to_where` rejects is `uncovered`, does not list it in `linked`, and names it with the field and its value in `to_rejected`; a row with no rejected counterpart has no `to_rejected` key. | Test |
| FR-084-AC-33 | A corpus with unread documents ([FR-024](./FR-024-parallel-repo-walk.md), AC-13 to AC-15) serializes with a top-level key `unread_documents` that names each of them; a row, a counterpart or a flow in such a document is missing from the report. Without one the key is absent. The FR-086 join carries the same key. | Test |
| FR-084-AC-34 | The report and the FR-086 join carry a top-level key `unread_sources` with the unread source files of every member's coverage report ([FR-050](./FR-050-declarative-coverage-computation.md), AC-82), each with the member's identity in `repo`; without one the key is absent. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-084-CON-1 | The report SHALL derive verification only from the `coverage_matrix`. | Design | Inspection |
| FR-084-CON-2 | The `relations` section SHALL NOT introduce a manifest key: the relations it reports are the FR-058 declarations. The flow section reads the `flow_rules` of FR-096 and adds none. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-096](./FR-096-flow-rules.md) (the flow section it embeds), [FR-058](./FR-058-upward-trace-completeness.md) (the declarations), [FR-050](./FR-050-declarative-coverage-computation.md) (the matrix), [FR-085](./FR-085-cross-repository-edge-resolution.md) (edge resolution across repositories)
- **Downstream**: the `quire-cli` relations subcommand (quire-cli FR-030), which renders this report and the flow section of [FR-096](./FR-096-flow-rules.md)
