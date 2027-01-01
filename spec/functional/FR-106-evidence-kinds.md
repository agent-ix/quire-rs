---
id: FR-106
title: "Evidence kinds: what a clause needs and where a record shows it"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/FR-073"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/FR-040"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/FR-031"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/FR-032"
    type: "depends_on"
  - target: "ix://agent-ix/quire-rs/FR-011"
    type: "depends_on"
  - target: "ix://agent-ix/quire-rs/FR-058"
    type: "depends_on"
  - target: "ix://agent-ix/quire-rs/StR-001"
    type: "traces_to"
---

# FR-106: Evidence kinds: what a clause needs and where a record shows it

## Description

An `outputCatalog` entry accepts a repository record by the name of its type
([FR-073](./FR-073-generic-clause-sets.md)). A clause pack then has to change for
every new type, and a pack cannot accept a type that its author does not know,
such as one of a customer's own module.

Quire SHALL let a clause ask for a kind of evidence and the facts it has to show.
Three declarations take part, and each stays with its owner.

**`evidence_kinds`** is a top-level manifest section, merged across modules like
`roles` ([FR-040](./FR-040-object-edge-vocabulary.md)). An entry has a
`description` and at least one entry in `facts`, which maps the name of a fact to
what it says. Any module may declare kinds.

**`provides`** on an artifact or object type maps an evidence kind to facts, and
each fact to the place where a record of the type holds it. A place is one of:

| Form | Place |
|---|---|
| `date: completed_on` | a key of `body_extraction.yield_pattern.match` |
| `completed: {field: outcome, is: [passed]}` | such a key, when it has one of these values |
| `person: {link: trained}` | a link of the record by this verb of `allowed_links` |

The second form exists because a record can hold a value that says the opposite
of the fact, such as a training that was failed. A type need not hold every fact
of a kind it provides.

**`needs`** on a clause maps the name of one of its `expectedOutputs` to evidence
kinds, and each kind to the facts that a record of it has to show:

```json
"expectedOutputs": ["training-record"],
"needs": { "training-record": { "completed-training": ["person", "completed"] } }
```

A record that shows all the facts of one of the kinds counts for that output. It
adds to the `producers` of the output and does not replace them. `needs` stands on
the clause and not on the catalog entry, because clauses that share an output can
ask for different facts.

A clause SHALL name at least one fact for each kind. The kind alone is only a claim
about a type.

Quire reads whether a record fills the place of a fact (`shown_facts`). A field is
read as extraction reads it: one value, or all of them when it declares
`multiple: true`. A record that holds only scaffolding, such as a comment, a heading
without text or a placeholder that a required field may not have
([FR-032](./FR-032-validate-document.md)), fills nothing. Extraction reads comments
and a reader does not see them, so a place counts only when it is filled both with
and without them. Quire does not look whether the target of a link exists, because one record cannot show that. It does not
say that the value is adequate, and it holds no evidence and no discharge: a
consumer decides what a record that shows the facts means for the clause.

### Unknown names

A kind that no loaded module declares, and a fact that a declared kind does not
have, is a non-fatal `UnknownEvidence` diagnostic that names the module and the
type or clause. Strict loading refuses on it, with one exception: a clause that
names a kind nobody declares. A clause pack stands alone, and is also loaded
without the module that owns the kinds. No record can count for such a kind.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-106-AC-1 | `evidence_kinds` entries of all loaded modules are readable from the `Registry` with their facts. An entry with an empty description, no fact, a fact without a description, an unknown key, or a blank or padded name of a kind or a fact fails its manifest, and the error names the part. | Test |
| FR-106-AC-2 | Of two entries with one name and different bodies the first is kept and a non-fatal `DuplicateEvidenceKind` names both modules; equal entries give no diagnostic. Strict loading refuses on the diagnostic. | Test |
| FR-106-AC-3 | A place in `provides` is a field name, a mapping with exactly `field` and a non-empty `is`, or a mapping with exactly `link`. The type exposes its kinds, facts and places; any other form refuses the type with a load failure that names the kind and the fact. | Test |
| FR-106-AC-4 | A place that names no key of the type's `match`, or no verb of its `allowed_links`, refuses the type with a load failure that names the kind, the fact and the place. | Test |
| FR-106-AC-5 | A type or a clause that names an undeclared kind, or a fact that its kind does not have, gives one `UnknownEvidence` diagnostic with the module and the type or the clause. Strict loading refuses on it, except on a clause whose kind no module declares. | Test |
| FR-106-AC-6 | `shown_facts` gives, for each kind that the type provides, the facts whose place the record fills, and nothing for a type without `provides`. | Test |
| FR-106-AC-7 | These fill no place: a blank value, an empty list, an empty pair of backticks, marks alone such as `-` or `...`, a placeholder of FR-032-AC-7 with or without marks around it, headings without text, a table without rows, a list or checklist of placeholders or bare markers, a link whose target is one of these or holds a `{{ … }}` marker, and a link row in a comment or a fenced code block. A table row counts when one of its cells does. Any text of a `code_block` fills its place, and so does the word `none`. `todo` and `tbd` are placeholders only as a word of their own that ends the value, has a colon after it or is in capitals. | Test |
| FR-106-AC-8 | A place with `is` is filled only by one of its values, read without surrounding backticks; a boolean or a number is compared by its text. A link counts from the frontmatter `relationships` and from every table under `## Relationships`, whether or not the module has the `relationships` mapping, by its verb. Whether its target exists is not looked up. | Test |
| FR-106-AC-9 | `needs` is unchanged by load and serialization, an absent member stays absent, and a diff that changes it reports the clause and conforms to `clause-diff-v1`. | Test |
| FR-106-AC-10 | `ClauseSet::validate` refuses `needs` that name an output the clause does not expect, no kind, no fact, a repeated fact, or a blank or padded name, and the error names the clause. | Test |
| FR-106-AC-11 | A field without `multiple: true` fills a place only by the value that extraction gives for it, not by a later one. Neither a comment nor a value inside one fills a place, and a value that extraction gives only without the comments fills none. | Test |

## Dependencies

- **Upstream**: [FR-011](./FR-011-body-extraction-dsl.md), [FR-013](./FR-013-archetype-loader.md), [FR-032](./FR-032-validate-document.md), [FR-040](./FR-040-object-edge-vocabulary.md), [FR-058](./FR-058-upward-trace-completeness.md), [FR-073](./FR-073-generic-clause-sets.md)
- **Downstream**: `agent-ix/spec-artifacts-process` declares the shared kinds; `agent-ix/quoin` carries `needs` into its clause policies; `agent-ix/dossier` accepts a repository record by its facts
