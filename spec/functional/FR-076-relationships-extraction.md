---
id: FR-076
title: "Relationships extraction to RelationDecl[]"
type: FR
verification_method: test
evidence:
  - kind: test_case
    ref: tests/it/semantic_relations.rs
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-019"
    type: "implements"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-040"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-041"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-070"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-072"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-075"
    type: "requires"
    cardinality: "1:1"
---
# FR-076: Relationships extraction to RelationDecl[]

## Description

When the engine extracts an object artifact whose module carries a
`semantic` block that names the mapping token `relationships`,
the engine SHALL extract the `## Relationships` section, authored as one table with the
columns `Name`, `Verb`, `Target`, and `Multiplicity`, to a semantic-core
`RelationDecl[]` with a name and a source span per row, under the record
keys `relations` and `relationSources`, with `availability.relations`.

The grammar follows `agent-ix/quoin` FR-104 (quoin PRs #553, #555 and #558); the
relocated fixtures `relationships.md`, `relationships.expected.json`, and
`relationships-cases.json` (CR-182), derived from `agent-ix/quoin` FR-104's own
fixtures with ownership transferred to quire-rs's `quire-fixtures` crate, are
the oracle. A relationship's category and
composition come only from the FR-040 `edge_types` registry entry of its
verb ([FR-040](./FR-040-object-edge-vocabulary.md)); an inverse
label is refused in favour of its forward verb
([FR-041](./FR-041-authorable-inverse-edges.md)).

## Inputs

- The document and the `SemanticContext` of
  [FR-070](./FR-070-typed-properties-extraction.md), with the module
  `semantic.mappings` and `semantic.imports`
  ([FR-069](./FR-069-semantic-module-contract-at-load.md)).
- The optional `RelationVocabulary` on the context: the extracting object
  type's name, the merged `edge_types` registry (verb →
  `{ category, inverse?, composite? }`) with its FR-041 inverse index, each object
  type's `roles`, and each object type's `allowed_links` (verb → target
  tokens). `validate_document` builds it from the loaded `Registry`: its
  merged `edge_types` and inverse index, and the `roles` and
  `allowed_links` of every active archetype, under the validated
  archetype's name. For a Filament request with `edgeTypes`, the surface
  supplies the vocabulary from that map and the `roles` and `allowed_links`
  of the object-type snapshots accepted for extraction. Omitted roles mean
  no role memberships. Missing or malformed link rules grant no targets.
  `edgeTypes` opts the whole request into vocabulary checks for types mapped
  to `relationships`, including types whose module contributes no verbs.
  An empty map opts in with zero registered verbs. Omitted or null `edgeTypes`
  supplies no vocabulary. The semantic-only Python entry supplies one only
  when the request carries `relationVocabulary`.
- The bundle package `<org>/<repo>` targets qualify under: the
  `BundleIndex` `package`, else the package of an explicit
  `ix://<org>/<repo>/…` source identity, never the semantic module's
  package. `validate_document` takes it from its caller
  (`validate_document_in_bundle`, or the Python binding's `bundle_package`);
  its other entry points, and bundle
  validation, which knows no repository identity, supply none. Filament
  supplies its `ix://<org>/<repo>/spec` source identity.
- The `BundleIndex` `artifacts`: every artifact `id` of the
  bundle with its frontmatter `object` type. Absent or empty `artifacts`
  is the no-bundle-index state. The artifact's own frontmatter `id` and
  `object` always count as a bundle artifact.
- The artifact's frontmatter `relationships` entries.
- The extracting object type's resolved `data_schema`: the schema the
  declaration record validates against, supplied by every surface that
  validates the record. A *typed relation key* is a top-level property of
  that schema which is an array of `SemanticId` and whose name is a verb in
  the type's `allowed_links`. The type admits a `relations` key exactly when
  the schema declares a `relations` property. The engine names no verb or
  key of its own. Where a surface supplies no `data_schema`, a type's rows are
  read as before this section existed.

## Outputs

- `relations`: `RelationDecl[]` in row order, each
  `{ verb, category, composite, target, multiplicity }` validating against
  the vendored semantic-core `RelationDecl.json`.
- `relationSources`: one `{ name, sourceSpan }` per `relations` element at
  the same index; `name` is the row's `Name` cell and `sourceSpan` the
  row's line span, built as FR-075 builds spans. Where the object type's
  schema declares no `relations`, there is no `relations` element to pair
  with: `relationSources` then holds one entry per table row in row order,
  each entry also carrying the row's `verb`, `target` and `multiplicity`
  cells as authored, so no typed row is dropped, and the i-th element of a
  typed key pairs with the i-th row of that key's verb. Where the schema
  declares both `relations` and a typed key, `relationSources` stays aligned
  with `relations` and carries no typed row. This is the semantic-core
  `0.2.0` carrier: when `agent-ix/filament-core-data#155` adds `name` and
  `sourceSpan` to `RelationDecl`, they move onto each element and
  `relationSources` is removed.
- The shared `RelationSource` carrier also admits optional `validationPath`.
  FR-081 uses that field only in its separate `recordRelations` output to
  identify the nested record occurrence; ordinary `relationSources` entries
  omit it and retain the behavior above.
- Each typed relation key of the object type (for example `emits` or
  `persists`): a `SemanticId[]` in row order, present when
  `availability.relations` is `available`. A row whose verb is a typed key
  lowers into that key only; its element is the row's identity
  (`ix://<package>/<id>`), and it contributes nothing to `relations`. When the
  schema declares no `relations`, no `relations` key is produced.
- `availability.relations`: `{ state, reason?, lossy }`.
- Diagnostics with `code`, `severity`, `line`, `section`, `reason`,
  `sourceSpan` of the declaring line, and a message naming the artifact
  path, the section, and the feature `relationships`.

## Behavior

### Selectable located carrier

- When a module names both `relationships` and `located-relationships` in `semantic.mappings`, the engine SHALL emit `formatVersion: 2` and select the embedded semantic-core 0.5.0 relationship carrier. Selection is explicit because a record with only typed identity-array projections can contain no relationship schema reference.
- Without the new token, the engine SHALL retain `formatVersion: 1`, the existing 0.4.4 table grammar, relationship output and positional source metadata described below.
- In the located carrier, the engine SHALL accept the existing four-column header or the same header followed by `Source Multiplicity`. It SHALL require the target `Multiplicity` cell and normalize an absent or blank source cell to lower zero, no upper bound and false collection flags. It SHALL validate each bound independently, report the first failing cell at the row, and use reason `source-multiplicity` for a failing source cell.
- In the located carrier, the engine SHALL emit all admitted rows as `relations` in authored order. Each row SHALL carry its exact name, both normalized bounds and its complete source span. Distinct names may share a target and verb. The engine SHALL omit the positional `relationSources` for this carrier and preserve the separate `recordRelations` output.
- In the located carrier, the engine SHALL project the schema-declared relationship keys under `record` without removing rows from the typed extraction. A same-pair frontmatter graph edge SHALL leave typed admission unchanged.
- A frontmatter key that claims a typed projection SHALL be refused with `semantic.duplicate-authority` and reason `frontmatter-key`. The conflict SHALL make only that record projection unavailable.
- A reference to a separately embedded 0.5.0 relationship schema SHALL resolve by full schema identifier. Existing semantic-core references SHALL retain the legacy resolution rule.

Gating and table shape:

- The engine SHALL read `## Relationships` as a relationship declaration
  only when `semantic.mappings` names `relationships`.
- When `semantic.mappings` does not name `relationships`, the engine SHALL
  treat `## Relationships` as prose, with no diagnostic and no
  `availability.relations`, unless a table whose header starts with `Name`
  and uses only the columns `Name`, `Verb`, `Target`, `Multiplicity` sits in
  the preamble or under any `##` section.
- If such a table sits in an artifact whose `semantic.mappings` does not
  name `relationships`, then the engine SHALL emit the error
  `semantic.feature-not-extractable` at its header line with `reason`
  `relationships` and `section` `preamble` or the heading text.
- If such a table sits in the preamble or under any `##` section other than
  `## Relationships` of an artifact whose `semantic.mappings` names
  `relationships`, then the engine SHALL emit the error
  `semantic.feature-not-extractable` at its header line with `reason`
  `relationships` and `section` `preamble` or the heading text.
- The engine SHALL read only the first table of the first
  `## Relationships` section, and only when its header columns are exactly
  `Name`, `Verb`, `Target`, `Multiplicity`, in that order.
- If that first table has any other header, or the section holds a list or
  a fence before or after the table, then the engine SHALL emit
  `semantic.feature-not-extractable` at the block's first line with
  `reason` `relationships`.
- If the section holds a second table, then the engine SHALL emit
  `semantic.duplicate-section` at its header line with `reason`
  `second-table`. If the artifact holds a second `## Relationships`
  section, then the engine SHALL emit `semantic.duplicate-section` at its
  heading line with `reason` `second-section`.
- If the `## Relationships` section holds no table, list, or fence, then
  the engine SHALL emit the warning `semantic.relationships-no-block` at
  the heading line with `reason` `no-block`.
- If the section holds a row outside every table
  ([FR-010](./FR-010-query-api.md#row-outside-every-table)), then the engine
  SHALL emit the error `semantic.row-outside-table` at each such row with
  `reason` `relationships`, also when the section holds no table.

Rows, with backticks around a cell stripped:

- The engine SHALL accept a `Name` cell only when it is an `Identifier`.
- The engine SHALL set `RelationDecl.verb` to the `Verb` cell and
  `category` to the verb's registry `category`, and set `composite` to
  `true` exactly when the registry entry declares `composite: true`, and
  `false` otherwise; `composite` is always present.
- The engine SHALL map a bare `Target` naming an artifact `id` of the bundle
  to `ix://<package>/<id>`.
- The engine SHALL lower an `ix://<org>/<repo>/<id>` target to
  `ix://<bundle package>/<id>` when `<org>/<repo>` equals the bundle's
  package ignoring ASCII case and `<id>` is a bundle artifact, and SHALL
  carry it verbatim when `<org>/<repo>` is a package in `semantic.imports`.
- When the context has no bundle index, the engine SHALL lower a bare
  `Target` in the id alphabet (an ASCII letter or digit, then ASCII letters,
  digits, `.`, `_`, `~`, `:`, or `-`) to `ix://<package>/<id>`, and an
  own-package `ix://<org>/<repo>/<id>` (package matched ignoring ASCII case)
  to `ix://<bundle package>/<id>`, without the existence and
  `allowed_links` checks. A title inside the alphabet cannot be told apart
  from an id and lowers the same way; a title outside it is refused as
  `target-not-id`.
- When a row lowers with a target checked against no bundle index, the
  engine SHALL emit the advisory `semantic.unresolved-target` at the row
  with `reason` `no-bundle-index` and a message naming the target.
- A bundle target SHALL satisfy an `allowed_links` token of the verb: `*`,
  the target's object type, or a role of that object type. A target with no
  object type satisfies only `*`. An imported target found in an explicitly
  indexed imported-artifact inventory SHALL satisfy the same `allowed_links`
  rule.
- For an imported target whose artifact inventory provides its declaration
  source span, the engine SHALL emit one `resolvedReferences` entry with the
  imported identity, the relationship row's source span, and the imported
  declaration's source span.
- An imported package with no imported-artifact inventory SHALL retain the
  imported identity verbatim for compatibility. The row has no
  `resolvedReferences` entry and no `semantic.unresolved-target` advisory.
- `Multiplicity` SHALL be present and map as the FR-070 multiplicity cell,
  with no upper bound for `*`.

Refusals, one diagnostic per row, first failing check only, in this order:

| Check | Code | `reason` |
|---|---|---|
| `Name` is not an `Identifier` | `semantic.invalid-model-cell` | `name-not-identifier` |
| `Name` repeats an earlier row's | `semantic.duplicate-model-entry` | `duplicate-name` |
| `Verb` is only a registry `inverse` label; the message names the forward verb and the target, and for the inverse of `specializes` the FR-075 `generalization` mapping | `semantic.invalid-model-cell` | `inverse-verb` |
| `Verb` is `specializes`; the message names the FR-075 `generalization` mapping | `semantic.invalid-model-cell` | `generalization` |
| `Verb` is neither a forward key nor an inverse label | `semantic.invalid-model-cell` | `unknown-verb` |
| `Verb` is not a key of the object type's `allowed_links` | `semantic.invalid-model-cell` | `verb-not-allowed` |
| the object type's schema declares no `relations` and the `Verb` is no typed relation key | `semantic.invalid-model-cell` | `verb-not-typed-key` |
| `Target` is a title, an unknown id, an own-package identity naming no artifact, or an identity of a package neither the bundle's nor imported | `semantic.invalid-model-cell` | `target-not-id` |
| a bundle target satisfies no `allowed_links` token | `semantic.invalid-model-cell` | `target-not-allowed` |
| an indexed imported target is present but satisfies no `allowed_links` token | `semantic.reference-kind-mismatch` | `wrong-kind` |
| `Multiplicity` is empty or malformed | `semantic.invalid-model-cell` | `multiplicity` |
| frontmatter `relationships` declares the same verb and target | `semantic.duplicate-model-entry` | `declared-in-frontmatter` |

A frontmatter target compares by identity: a bare id maps to
`ix://<package>/<id>`, and an `ix://<org>/<repo>/…/<id>` path to
`ix://<org>/<repo>/<id>`, with `<org>/<repo>` replaced by the bundle package
when it equals it ignoring ASCII case (so a frontmatter `ix://Acme/Widgets/X`
and a row lowered to `ix://acme/widgets/X` are the same entry); an entry without `type` is `references`
([FR-026](./FR-026-intra-spec-reference-resolution.md)).

Typed relation keys:

- Where a verb is a typed relation key of the object type, the engine SHALL
  lower the row into that key and SHALL NOT add it to `relations`. Every
  other check of this section applies to the row first and unchanged (the
  refusals table, `allowed_links`, the bundle index states, the advisories),
  so a typed row is refused for exactly the reasons a `relations` row is.
- The engine SHALL keep the `Target` grammar of this section.
  The engine SHALL resolve the `Target` through the one shared resolver in
  its *id-only* form, the form that lowers a row today: a title is
  `target-not-id`, never a name match.
  With no bundle index, the engine SHALL lower an id-alphabet or
  own-package `Target` unchecked into the typed key and emit
  `semantic.unresolved-target` with `reason` `no-bundle-index`
  ([FR-075](./FR-075-model-feature-extraction.md) emits the same advisory for
  a model cell and then sets `availability.model` `unavailable`, because a
  name cannot be lowered unchecked), so a typed row has this one answer with
  and without an index. The same declaration resolves to the same
  `SemanticId` in an FR-075 reference item and in an FR-076 `Target`; that
  sameness is claimed for these two only.
- The engine SHALL derive a typed key from the `## Relationships` rows only.
- The module loader SHALL refuse a locator that duplicates a typed key, as
  [FR-069](./FR-069-semantic-module-contract-at-load.md) specifies; the typed
  keys are the ones this section derives.
- The engine SHALL emit `semantic.duplicate-authority` at the first line of a
  document, with `reason` `frontmatter-key`, when its frontmatter carries a
  typed key.
- The engine SHALL NOT merge two declaration sites.
- Where the schema declares no `relations`, a row whose verb is not a typed
  relation key is `semantic.invalid-model-cell` with `reason`
  `verb-not-typed-key` at the row, checked after `verb-not-allowed`.
- A header-only table yields `available` with each typed key present and
  empty. Where the schema declares no `relations`, there is no `relations`
  and no `relationSources`; otherwise they are empty as above.
- In format 2, when the resolved object data schema has no relation projection
  and the object declares no Relationships table locator, an authored table
  SHALL emit `semantic.record-invalid` naming `relations` at the table header
  with reason `unowned-relationships-table`, whether or not it has rows, and
  make the relation stream unavailable. A typed relation key, a generic
  relation projection, a derived aggregate member projection, or a
  Relationships table locator admits an empty section. The format 1 and
  schema-free extraction rules continue to apply to their respective surfaces.

Availability:

- While `semantic.mappings` names `relationships`, the engine SHALL report
  `not_applicable` for an artifact with no `## Relationships` section or
  with a section that holds no block, unless a refusal elsewhere in the
  artifact carries an error.
- When the section's table was read and the context carries no
  `RelationVocabulary`, the engine SHALL check no row, emit one advisory
  `semantic.relationships-no-vocabulary` at the section heading with
  `reason` `no-relation-vocabulary`, and report `unavailable` with reason
  `no-relation-vocabulary`, unless a header, block, or section error
  already makes the feature unavailable, in which case that error alone is
  reported.
- When the section's table was read, the context carries a
  `RelationVocabulary`, and no bundle package is known, the engine SHALL
  check no row, emit one advisory `semantic.relationships-no-bundle-package`
  at the section heading with `reason` `no-bundle-package`, and report
  `unavailable` with reason `no-bundle-package`, unless a header, block, or
  section error already makes the feature unavailable, in which case that
  error alone is reported. This state extends FR-104 on a surface quoin
  covers since quoin PR #558 (cases `no-bundle-package` and
  `no-bundle-package-second-table`).
- A `no-bundle-index` advisory SHALL NOT make the feature lossy or
  unavailable.
- If any row carries an error, then the engine SHALL emit no
  `no-bundle-index` advisory for the rows that passed their checks
  (quoin PR #558, case `no-bundle-index-mixed-rows`).
- When the table has a header and no rows, the engine SHALL report
  `available`, not lossy, with empty `relations` and `relationSources`.
- If any header, block, section, or row of the feature carries an error,
  then the engine SHALL report `unavailable` with reason
  `entry-errors: lines <lines>` (ascending, deduplicated, joined with `, `)
  and carry no `relations` and no `relationSources`.
- Where a mapping fixture case expects a kind `unavailable` through entry
  errors, it SHALL state the reason as `reasonLoci`, an array of the same
  `locus` names its diagnostics use, in ascending line order with one entry per
  distinct line, and carry no line number in a reason. The harness SHALL
  resolve each locus to its line in the case's artifact and compare those lines
  with the lines the engine's `entry-errors` reason lists, so a case with
  errors on several lines is expressible.
- `lossy` SHALL be `true` only under `compatibility_posture: declared-lossy`.

> **CR-193 note (2026-11-08, agent-ix/quire-rs#435, PLAT-55):** the original
> text lowered every row into `relations`, so a type whose record forbids
> `relations` (`process`, `repository`) failed with `semantic.record-invalid`,
> and `emits` / `persists` had no extractor. PLAT-55 asked for each key to be
> read from its own manifest locator; this CR changes direction, as
> spec-objects-business FR-007-AC-9 requires: the keys are derived from the
> `## Relationships` rows, so a locator for them is a second declaration site
> and is refused. Rows now lower into the typed keys that the object type's
> `data_schema` declares, through the resolver shared with FR-075. Affected
> criteria: FR-076-AC-8 and -AC-14 are unchanged for types without typed
> keys; the new AC-16..20 and CON-3 cover the rest. A type that declares typed
> keys has no fallback to `relations`.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-076-CON-1 | An artifact whose module does not name `relationships` and that holds no relationship-shaped table SHALL yield a record byte-identical to the FR-075 record: no `relations`, `relationSources`, or `availability.relations` key. | Compatibility | Test |
| FR-076-CON-2 | The engine SHALL NOT derive a relationship's category or composition from the verb's spelling, the target's name, or the object type's roles. | Correctness | Test |
| FR-076-CON-3 | A typed relation key SHALL hold only `SemanticId`s: resolved bundle declarations, imported identities, or the unchecked identities of the no-bundle-index state. | Correctness | Test |
| FR-076-CON-4 | The engine SHALL read a typed relation key from the `## Relationships` rows only. | Correctness | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-076-AC-1 | The relocated fixture `relationships.md` extracts to exactly the `relations`, `relationSources`, and `availability` of `relationships.expected.json` under its recorded `context`; each `relations` element validates against semantic-core `0.2.0` `RelationDecl.json`. | Test |
| FR-076-AC-2 | The `relationships-cases.json` cases `verb-unknown`, `verb-inverse-label`, `verb-not-allowed`, and `verb-specializes` yield their expected code, line, `section`, `reason`, and `messageContains` substrings. | Test |
| FR-076-AC-3 | The cases `target-title`, `target-undeclared-id`, `target-own-package-undeclared-id`, `target-qualified-not-imported`, `target-not-allowed-object-type`, `target-not-allowed-behavioral`, and `target-qualified-import` yield their expected diagnostics, `relations`, and `relationSources`. | Test |
| FR-076-AC-4 | The cases `multiplicity-malformed`, `multiplicity-inverted`, and `multiplicity-empty` yield `semantic.invalid-model-cell` with `reason` `multiplicity` at the row. | Test |
| FR-076-AC-5 | The cases `name-not-identifier`, `duplicate-name`, and `declared-in-frontmatter` yield their expected diagnostics. | Test |
| FR-076-AC-6 | The cases `column-missing`, `column-extra`, `bullet-list`, `second-table`, `second-section`, and `list-after-table` yield their expected diagnostics with `availability.relations` `unavailable`. | Test |
| FR-076-AC-7 | The cases `mapping-not-declared`, `subset-header-unowned-section`, `preamble-table`, `prose-without-mapping`, `token-table-other-section`, and `token-preamble-table` yield their expected diagnostics and availability. | Test |
| FR-076-AC-8 | The cases `good-and-bad-rows`, `two-error-lines`, `header-only`, `section-absent`, and `first-failing-check-only` yield their expected availability, and every case of `relationships-cases.json` emits exactly `exactDiagnostics` diagnostics, each with a `sourceSpan` of its line. | Test |
| FR-076-AC-9 | Every record of AC-1..AC-8 and AC-10..AC-12 validates against `semantic-v1.schema.json`; every existing semantic case record is unchanged; `declaration_record` carries `relations` when extracted; an artifact without the token or a relationship-shaped table carries no relations keys (CON-1); renaming a verb while keeping its registry entry changes only `verb` (CON-2). | Test |
| FR-076-AC-10 | The cases `no-relation-vocabulary` and `no-relation-vocabulary-second-table` yield their expected diagnostics and `availability.relations`, with no `relations`. | Test |
| FR-076-AC-11 | The cases `no-bundle-index`, `no-bundle-index-title-target`, `no-bundle-index-own-package-identity`, and `no-bundle-index-bad-multiplicity` yield their expected diagnostics, `relations`, `relationSources`, and `availability.relations`. | Test |
| FR-076-AC-12 | The case `prose-only-section` yields the `semantic.relationships-no-block` warning at the heading and `availability.relations` `not_applicable`. | Test |
| FR-076-AC-13 | `validate_document` over a loaded registry checks relationship rows against the registry's `edge_types`, `roles`, and `allowed_links`: a row whose own-id target satisfies a role lowers with no finding, and an unregistered verb, an inverse label, and a disallowed target are errors. Filament extraction without `edgeTypes` and the semantic-only Python entry without `relationVocabulary` report `no-relation-vocabulary`. | Test |
| FR-076-AC-14 | With no bundle index, rows `references FR-005 1..1` and `references FR-006 many` yield exactly one diagnostic, the `multiplicity` error at line 21, and `availability.relations` `unavailable` with reason `entry-errors: lines 21`. | Test |
| FR-076-AC-15 | Targets qualify under the bundle package, else the source identity's package: through `validate_document_in_bundle` an own-package `ix://` target lowers with the `no-bundle-index` advisory and a frontmatter duplicate is refused across the bare and `ix://` forms; with no bundle package, the Python entry and `validate_document_in_registry` report `no-bundle-package` with one heading advisory; the Python `validate_document` binding's optional `bundle_package` routes to `validate_document_in_bundle`. | Test |
| FR-076-AC-16 | For a `process` schema declaring `emits` and no `relations`, the row `done \| emits \| event-001 \| 0..1` yields `emits` `["ix://<org>/<repo>/event-001"]`, no `relations`, one `relationSources` entry with `name` `done`, `verb` `emits`, `target` `event-001`, `multiplicity` `0..1` and the row's span, and `availability.relations` `available`; a `repository` schema declaring `persists` with `orders \| persists \| aggregate-root-001 \| 0..*` yields `persists` the same way; an `aggregate_root` with two `emits` rows yields two elements in row order; each record validates against `semantic-v1.schema.json`. | Test |
| FR-076-AC-17 | On a typed-only type, the rows `x \| emits \| nope \| 1`, `x \| emits \| <title of an event> \| 1`, a target whose object type `allowed_links` refuses, `x \| triggers \| event-001 \| 1`, and a registry inverse label yield the refusals `target-not-id`, `target-not-id`, `target-not-allowed`, `verb-not-typed-key` and `inverse-verb`, one diagnostic per row, with `availability.relations` `unavailable` and no typed key, `relations` or `relationSources`; the control row with a resolving event id yields none. | Test |
| FR-076-AC-18 | A header-only `## Relationships` table on a typed-only type yields `available`, the typed key `[]`, no `relations` and no `relationSources`; on a type whose schema declares `relations` and `emits`, a table with one `emits` row and one `references` row yields `emits` of one element, `relations` of one element and `relationSources` of one entry paired with that `relations` element. | Test |
| FR-076-AC-19 | The FR-069 module-load refusal (FR-069-AC-13) fires for a `table_row` locator keyed `emits` on an object type whose schema has a typed key `emits`; an artifact whose frontmatter carries `persists:` on a `repository` yields the same code with `reason` `frontmatter-key` at line 1; the control (neither site) yields neither. | Test |
| FR-076-AC-20 | With no bundle index, a typed row `done \| emits \| event-001 \| 1` lowers `emits` `["ix://<package>/event-001"]` with one `semantic.unresolved-target` advisory (`no-bundle-index`) and `availability.relations` `available`; the same declaration in a model reference item and in a typed row resolves to one `SemanticId` under a bundle; a row `x \| emits \| OrderPlaced \| 1` is `target-not-id`; a type whose schema has no typed key yields a record byte-identical to AC-1 (CON-1). | Test |
| FR-076-AC-21 | `tests/fixtures/semantic/cases.json` carries, for each of `emits` on `aggregate_root`, `emits` on `process` and `persists` on `repository`, a case with `issue_ref` `PLAT-55` asserting the lowered identity, a refusal case and a control asserting its `absent_diagnostic_reasons`. | Test |
| FR-076-AC-22 | In `relationships-cases.json` and `operations-cases.json`, no `availability` states an `entry-errors` reason as a string: every kind unavailable through entry errors states `reasonLoci`, including a case with two erroring rows (`row`, `second-row`); the harness fails when the engine's reason lines differ from the resolved loci. | Test |
| FR-076-AC-23 | The own-package check on a `## Relationships` `ix://<org>/<repo>/<id>` target compares the target's package with the bundle package under ASCII case folding on both sides, and a matching target lowers to the identity `ix://<declared bundle package>/<id>` in the declared package's spelling, not the cell's: with bundle package `acme/widgets`, the cells `X` and `ix://Acme/Widgets/X` both lower `ix://acme/widgets/X`, and with bundle package `Acme/Widgets` the cell `ix://acme/widgets/X` lowers `ix://Acme/Widgets/X`, and a frontmatter `relationships` entry `ix://Acme/Widgets/X` under bundle package `acme/widgets` compares as `ix://acme/widgets/X`, so a row declaring the same verb and target is `declared-in-frontmatter`. A target under another package without an import is still refused with `semantic.invalid-model-cell` and reason `target-not-id`. | Test |
| FR-076-AC-24 | An imported target present in an explicit imported-artifact inventory is checked against `allowed_links`: an allowed target with an indexed declaration source span emits one `resolvedReferences` entry carrying its identity, the authored relationship row span, and target declaration span; a wrong-kind target yields `semantic.reference-kind-mismatch` with reason `wrong-kind` at the row and includes the target span when present; an absent ID in an indexed imported package yields `semantic.invalid-model-cell` with reason `target-not-id` at the row. When the imported package has no artifact inventory, the imported identity is retained verbatim as a relation, with no diagnostic or `resolvedReferences` entry. | Test |
| FR-076-AC-25 | The located carrier retains all relationship rows and full byte spans for generic, typed-only, and mixed record projections. Distinct authored names retain the same allowed verb and target independently, including alongside the same frontmatter graph edge. Legacy extraction retains positional sources. | Test |
| FR-076-AC-26 | An omitted or blank source bound emits the same unbounded default. A valid explicit source bound is independent of the target bound, and malformed or inverted bounds fail at the row naming the appropriate column. | Test |
| FR-076-AC-27 | The old and new relationship schemas resolve to their respective wire shapes by identifier, using the existing shared definitions for the selected carrier. | Test |
| FR-076-AC-28 | A format-2 table on a value object with no locator or relation projection is refused once as `semantic.record-invalid` naming `relations` at the authored header, both with and without rows and also through document validation. A declared table locator, generic or typed relation projection, or derived aggregate member projection admits the empty table. Format 1 still emits its positional empty relation stream. | Test |
| FR-076-AC-29 | CR-PLAT-1400. Filament extraction with `edgeTypes` lowers a relationship to a target whose type satisfies the source's allowed role, with the registered category and composition, qualified identity, and `available` relations under `dataJson.semantic`. Unknown verbs, inverse labels, missing source link rules and disallowed targets retain their row refusals. Omitting `edgeTypes` produces the legacy advisory and unavailable state with no relations. | Test |
| FR-076-AC-30 | (PLAT-3233) A `## Relationships` row below a blank line yields `semantic.row-outside-table` at the row and `availability.relations` `unavailable`; a section with such rows only yields it instead of `semantic.relationships-no-block`. | Test |

## Dependencies

- **Upstream**: [FR-040](./FR-040-object-edge-vocabulary.md), [FR-041](./FR-041-authorable-inverse-edges.md), [FR-069](./FR-069-semantic-module-contract-at-load.md), [FR-070](./FR-070-typed-properties-extraction.md), [FR-072](./FR-072-semantic-extraction-surface.md), [FR-075](./FR-075-model-feature-extraction.md); `agent-ix/quoin` FR-104 and its mapping fixtures
- **Downstream**: `agent-ix/spec-objects-business` (Process, Repository and AggregateRoot schemas; TC-097 and TC-098), `agent-ix/filament-core-data#155` (`RelationDecl` `name` and `sourceSpan`), `agent-ix/filament-core-data#156` (`RelationDecl` lowering from extraction), `agent-ix/filament-core-service#32` (`edge_types` and `roles` in the registry snapshot), `agent-ix/quire-cli#91`, `agent-ix/quoin#557`, and `agent-ix/quire-rs#437` (callers pass the bundle package to `validate_document_in_bundle`)
