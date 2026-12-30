---
id: FR-073
title: "Generic rights-aware clause sets"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/FR-013"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/FR-055"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/StR-001"
    type: "traces_to"
---

# FR-073: Generic rights-aware clause sets

## Description

Quire shall load and evaluate domain-neutral clause sets supplied by modules.
The engine defines only the transport, applicability, rights, and comparison
contracts; it contains no built-in publication, clause inventory, or mapping.

A clause-set file identifies its authority, id, version, and rights posture. It may declare classification dimensions, expected
output types, clauses, and directed crosswalks. Clauses retain their force,
subjects, obligated actors, approval roles, authoring styles, applicability,
and expected outputs.

Applicability is a predicate, not a stored boolean. The expression vocabulary
is `all`, `any`, `not`, `eq`, `in`, and `at_least`. Evaluation returns one of
`binding`, `not_binding`, or `unresolved`. A missing context dimension, unknown
value, or incomparable value remains unresolved and never silently becomes
false.

Each `not_binding` clause carries the reason in `reasons`: for each context value that
decided the outcome, one entry with the code `context_value`, the dimension and the
value. A reader of a report can then see why a clause does not apply. A `binding` clause
carries no reason.

Clause text is loadable only when the file declares `rights.text` as `original`,
`explicitly_cleared` or `licensed`. Explicit clearance carries a review
reference. `licensed` text may be loaded and used locally, needs no
clearance reference, and is restricted from publication under
[FR-083](./FR-083-clause-set-publishability.md). `text: none` prohibits clause
text. A citation-only or structure-only module can keep titles, identifiers, and
official links while omitting clause text.

Each `outputCatalog` entry (`ExpectedOutput`) carries `kind` and `description`
and may carry `producers`, the machine-checked binding of the output to what
produces it. `producers` is a list of retained record kind strings. Rules:

- Quire SHALL accept a catalog entry with no `producers` member. An absent
  member means the output is not machine-produced (for example a
  customer-supplied record or a procedure); Quire SHALL NOT supply a default
  list.
- Quire SHALL accept `producers` only as a non-empty list of distinct kind
  strings, none empty and none with leading or trailing whitespace.
  `ClauseSet::validate`, and therefore loading, SHALL reject an empty list, a
  duplicate kind, and an empty, whitespace-only or whitespace-padded kind, and
  the error SHALL name the `outputCatalog` key.
- Quire SHALL NOT check kinds against a vocabulary. The set of kinds is open
  and Quire validates the shape of `producers` only.
- `producers` names record kinds, not commands or tools; the catalog carries no
  other producer binding.
- Quire SHALL round-trip `producers`, as the camelCase member `producers`,
  unchanged and in order through the `ExpectedOutput` struct and the clause-set
  JSON and YAML forms.
- Quire SHALL NOT serialize an absent `producers` member as an empty list.
- Informative: quoin FR-211 reads `producers` to decide which retained record
  kinds satisfy an expected output; a record whose kind is in the list
  satisfies it. Its kinds include `run`, `scan`,
  `mock-inspection`, `analysis-report` and `scenario`, plus the `subject.kind`
  of experiment and operational records.

A clause may carry `notExcludable`, a text that says why nobody may exclude it
or decide it away (for example a management-system requirement that its source
allows no exclusion of). Quire SHALL accept the member only as a non-blank
string, SHALL round-trip it, and SHALL NOT write it when it is absent. Quire
holds no dispositions: a consumer that accounts for discharge SHALL leave such a
clause open when a disposition names it, and give the text as the reason.

A clause-set file holds only the members that
[`schemas/input/clause-set-v1.schema.json`](../../schemas/input/clause-set-v1.schema.json)
declares, at every level. A member it does not declare could carry the text or a
title of a source into a pack while the engine read nothing of it. Rules:

- Loading SHALL refuse a clause-set file with an undeclared member in the set, a
  clause, or any object nested in either, whatever its value.
- Loading SHALL refuse an applicability node with a member its `op` does not take.
- The error SHALL name the file, the member, its place in the file and, inside a
  clause, the clause id.
- Loading SHALL refuse a JSON or YAML clause-set file that gives a key twice in
  one mapping, because only the last value is read and the file still holds the
  other.
- Loading SHALL refuse a clause-set file that it cannot read whole as data:
  one with a YAML tag that is not a core schema tag, a key that is no scalar, a
  lone surrogate, bytes that are not UTF-8, nesting past the reader's limit or a
  second document. A member that the engine does not read is no exception.
- Loading SHALL refuse two keys of one mapping that read as one name, such as
  `0x1` and `"0x1"`, and the key `$serde_json::private::RawValue`, under which
  the reader takes another value for the mapping. In both cases part of the file
  would not be checked.
- Besides the members this requirement names, the schema declares the members that
  modules record beside them (for example `scope`, `numberSources`, `labels` and
  a clause's `reportingObligations`). Quire checks their shape and does not read
  them. A module that needs another member adds it to the schema first.

Clause diff covers the output catalog as well as clauses. The diff reports
catalog entries added, removed, and changed between the two versions, keyed by
catalog name; a changed entry reports its before and after `kind`,
`description` and `producers`. The `clause-diff-v1` document carries this in a
top-level `outputCatalog` member with `added`, `removed` and `changed` arrays,
and its schema SHALL declare that member.

### Digests of the source

A pack often may not hold the words of a rule, and it holds nothing of the
explanation that a source publishes beside a rule. A new edition can change
either while the pack says the same as before. A clause may therefore carry
`sourceDigests` with `rule`, `explanation` or both: `sha256:` and the lower-case
SHA-256 of the UTF-8 text, with each run of white space as one space and none at
the ends. A part that the source does not have carries the digest of the empty
text, so that a first explanation is a change. Quire SHALL refuse a digest in
another form, because the same words would then look changed.

Clause diff SHALL report in `sourceWords`, for the rules and for the explanations
apart, the clauses of both versions whose digests differ, and the number of those
without a digest in one of the versions, so that silence is never read as "no
change". A clause that differs in its digests alone SHALL NOT be in `changed`.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-073-AC-1 | A module may reference clause-set JSON or YAML inside its root; loading rejects path escape, malformed content, invalid rights posture, duplicate clause ids, and unresolved local output or crosswalk references. | Test |
| FR-073-AC-2 | The public model preserves authority, id, version, force, subjects, obligated actors, approval roles, styles, expected outputs, and directed equivalent/partial/informative crosswalks without a domain-specific enum. | Test |
| FR-073-AC-3 | `all`, `any`, `not`, `eq`, `in`, and ordered `at_least` expressions evaluate to binding, not-binding, or unresolved; missing, unknown, and incomparable context never becomes not-binding by default. | Test |
| FR-073-AC-4 | Diff requires the same authority and id and reports added, removed, and changed clauses between exact versions. | Test |
| FR-073-AC-5 | Binding and diff JSON conform to the hand-authored `clause-binding-v1` and `clause-diff-v1` schemas. | Test |
| FR-073-AC-6 | Clause text is rejected unless declared original, explicitly cleared or licensed, and explicit clearance requires a review reference; the engine and fixtures contain no external publication text. | Test |
| FR-073-AC-7 | A catalog entry with `producers: ["run", "scan"]` loads, and serializing the clause set and loading it again yields the same entry with the same list in the same order, in both JSON and YAML. | Test |
| FR-073-AC-8 | A catalog entry without `producers` loads with no producers and serializes without a `producers` member; it is not treated as an empty list. | Test |
| FR-073-AC-9 | `ClauseSet::validate`, and therefore loading, rejects a catalog entry whose `producers` is an empty list, contains the same kind twice, or contains an empty, whitespace-only, or leading/trailing-whitespace kind, and the error names the `outputCatalog` key. | Test |
| FR-073-AC-10 | A catalog entry whose `producers` contains a kind that no fixture or engine list defines (for example `vendor-experiment`) loads without error. | Test |
| FR-073-AC-11 | Diff of two versions that differ in `outputCatalog` reports an entry present only in the later version under `outputCatalog.added`, one present only in the earlier under `outputCatalog.removed`, and an entry whose `kind`, `description` or `producers` differs under `outputCatalog.changed` with its name and before/after values; identical catalogs yield three empty arrays. | Test |
| FR-073-AC-12 | A diff document that carries `outputCatalog` conforms to `clause-diff-v1`, and a document without the member does not. | Test |
| FR-073-AC-13 | A `not_binding` clause names each context value that decided it, once: the value that failed an `eq`, `in` or `at_least`, the first failing term of an `all`, every term of an `any`, and, under a `not`, what made the negated term hold: the value that matched, every term of an `all`, or the first matching term of an `any`. A `binding` clause has no reason, and an `unresolved` clause names only what is missing, unknown or incomparable. | Test |
| FR-073-AC-14 | A clause with `notExcludable` keeps the text through load and serialization, a clause without it serializes no such member, a blank text is rejected with an error that names the clause, and a diff that changes the member reports the clause and conforms to `clause-diff-v1`. | Test |
| FR-073-AC-15 | An undeclared member in the set, a clause, or any object nested in either (rights, source, dimension, output, applicability node, crosswalk, crosswalk target, reporting obligation) fails load with an error naming the file, the member and, inside a clause, the clause id, in JSON and YAML; this includes a misspelled declared member, an empty value, a YAML key that is a number, boolean or null and a member the applicability `op` does not take. The failed set is not in the loaded module. | Test |
| FR-073-AC-16 | A clause-set file, JSON or YAML, that gives a key twice in one mapping fails load with an error naming the file, the key and, inside a clause, the clause id. | Test |
| FR-073-AC-17 | A clause set that carries every member the schema declares loads. | Test |
| FR-073-AC-18 | A clause-set file that cannot be read whole (a YAML tag that is not a core schema tag, a key that is no scalar, a lone surrogate, bytes that are not UTF-8, nesting past the reader's limit, a second document), or that has the key `$serde_json::private::RawValue`, fails load with an error naming the file, wherever in the file it stands, and the set is not in the loaded module. | Test |
| FR-073-AC-19 | (PLAT-3586) A clause set gives the dimensions that at least one clause asks for in its applicability, at any depth of `all`, `any` and `not`. A declared dimension that no clause asks for is not among them. | Test |
| FR-073-AC-20 | (PLAT-3522) A clause with `sourceDigests` keeps them through load and serialization, one without them serializes no such member, and a digest in another form than `sha256:` and 64 lower-case hexadecimal digits is refused with an error that names the clause. | Test |
| FR-073-AC-21 | (PLAT-3522) Diff of two versions names under `sourceWords.explanation.changed` a clause whose explanation has another digest and under `sourceWords.rule.changed` one whose rule has, counts under `notCompared` each clause of both versions without a digest in one of them, and keeps a clause that differs in digests alone out of `changed`. The document conforms to `clause-diff-v1`. | Test |

## Dependencies

- **Upstream**: [FR-013](./FR-013-archetype-loader.md), [FR-055](./FR-055-published-output-contract.md)
- **Downstream**: `agent-ix/quire-cli` for JSON, TSV, and human evaluation and diff views; `agent-ix/quoin` for discharge accounting over binding results
