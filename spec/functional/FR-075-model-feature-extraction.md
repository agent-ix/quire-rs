---
id: FR-075
title: "Model feature extraction driven by the module manifest"
type: FR
verification_method: test
evidence:
  - kind: test_case
    ref: tests/it/semantic_model.rs
  - kind: test_case
    ref: tests/it/semantic_contract.rs
  - kind: test_case
    ref: tests/it/semantic_systems.rs
  - kind: test_case
    ref: tests/it/semantic_features.rs
  - kind: test_case
    ref: tests/it/field_links.rs
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-019"
    type: "implements"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-069"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-070"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-071"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-072"
    type: "requires"
    cardinality: "1:1"
---
# FR-075: Model feature extraction driven by the module manifest

## Description

When the engine extracts an object artifact whose module carries a
`semantic` block, the engine SHALL extract every model feature the artifact
declares (generalization, abstract types, presence, subsetting,
redefinition, effect frames, the links of one field, populations, the
  object-type sections, the systems-model tables, enterprise value-stream
  stages and bindings, the feature order, and the
dimension and unit tables) into typed declarations with source spans, under the
record key `model`.

The engine SHALL extract a feature only when the module manifest declares
it. An artifact that declares a feature its manifest does not declare SHALL
be refused with the artifact, the section, and the span. The engine SHALL
NOT infer or approximate a feature from any other form.

A declaration's identity is its artifact `id`; its class name is the
declared name (the artifact `title`). Clauses are written in `quire`, the only
checked clause language; the engine carries them by
clause id and never parses them
([FR-071](./FR-071-clause-and-operation-extraction.md)).

## Inputs

- The document and the `SemanticContext` of
  [FR-070](./FR-070-typed-properties-extraction.md) and
  [FR-071](./FR-071-clause-and-operation-extraction.md).
- The module `semantic.mappings` list, recorded on `SemanticModule` at load
  ([FR-069](./FR-069-semantic-module-contract-at-load.md)). The feature
  tokens are `generalization`, `abstract-types`, `presence`, `subsetting`,
  `redefinition`, `effect-frames`, and `field-links` ([CR-002](#cr-002-plat-3330-links-of-one-field)).
- The object type's typed `body_extraction` DSL. A `table_row` locator in
  `yield_pattern.match` or `yield_pattern.per_match` (a fallback chain
  included) declares a model table when its match key is that table's
  Member name in the Outputs table (`values`, `connection`, …), it sets
  `under_section`, its `assert.columns` start with that table's key column
  and name only that table's columns, and its `assert.optional_columns` name
  none of that table's required columns. A locator whose key names no table
  declares none. A Rust caller supplies it with
  `SemanticContext::with_body_extraction`, the one path every surface uses;
  without it no model table is declared. The same typed DSL gives the
  sections a document must carry through `RequiredSections::from_extraction`,
  the one reader of required sections; no surface scans DSL JSON keys of its
  own.
- The object type's construct `references` (the module's `construct`
  declaration, member name to role list, for example
  `transitions: [event-like]`), read by the admission rule of "Declaration
  references". Its carrier is a `construct_references` member on
  `SemanticContext`, set with `with_construct_references`. Per surface:
  - `validate_document` and its registry variants take it from the compiled
    archetype's `construct()` inside `RelationVocabulary::from_registry`'s
    caller (`semantic_findings`); the compiled archetype already holds it.
  - Filament `attach_semantic` receives no construct today: the
    `SemanticSnapshot` and `CompiledObjectType` carry none. This is an
    implementation requirement: the Filament snapshot MUST carry the object
    type's construct `references`, and `attach_semantic` MUST pass them into
    the context. Until it does, the Filament surface applies the
    `allowed_links` tier and then the admit-any tier, and the construct tier
    is untested there.
  - The Python entry supplies it only when the request carries
    `constructReferences`, as it supplies `relationVocabulary`.
  A context without construct references skips the construct tier.
- The document path. The Filament and Python surfaces pass the artifact
  path; `validate_document` has no path, and its spans and messages name
  `<document>`.
- Source-aware bundle entries. A caller MAY attach `sourceSpan` to a
  `BundleArtifact` or `ImportedArtifact`; it is the declaring artifact's
  source identity, path, and frontmatter `id` locus. The index remains an
  explicit input and resolution performs no module or artifact loading.
- Each bundle artifact's declared operation names (`BundleArtifact.operations`
  on the `SemanticContext`'s bundle index): what an allocation `Source` of
  `<id>/<member>` checks `<member>` against. Every surface that supplies a
  bundle — the Rust API, the Filament `semanticBundle` JSON request, and the
  Python `bundle` argument — supplies `operations` for every artifact it
  lists; the field is required, not defaulted (Outputs). Corpus mode
  (`BundleIndex::from_documents`) derives it itself, from
  `clauses::declared_operation_names`. When `<id>` names the artifact's own
  document (a self-reference), `<member>` is checked the same way, against
  that same `declared_operation_names` scan run on the artifact's own text,
  not against the bundle at all.
- `declared_operation_names`' name list contains one entry per `### <name>`
  heading under a document's `## Operations` section: every heading whose
  text is an `Identifier`, read from the heading itself, independent of
  whether that operation's own body parses without error and independent of
  whether any *other* operation's body has an error. `extract_operations`'s
  own `operations` (FR-071 Outputs) is a separate list: the whole document's
  operations parsed as full declarations, present only when every one of
  them parses without error. A `<member>` check against a heading that
  exists but whose body is malformed still lifts; only a `<member>` naming
  no heading at all is refused.

## Outputs

`model` on the FR-072 record, present exactly when `availability.model` is
`available`, with these optional members. Every `sourceSpan` is a
semantic-core `SourceLocus` built as FR-071 builds clause spans: `startLine`
the declaring line, `startColumn` 1, `endLine` the same line, `endColumn` one
past that line's byte length.

The top-level `resolvedReferences` sidecar carries a resolved identity with
its authored `referenceSpan` and the target declaration's `targetSpan` when
the explicitly supplied bundle index has that location. A wrong-kind
diagnostic carries `sourceSpan` and `targetSpan`; an unresolved id carries
only the reference locus.

| Member | Declared in the artifact | Entry |
|---|---|---|
| `identity` | frontmatter `id` | `{ value, sourceSpan }` |
| `displayName` | frontmatter `title` | `{ value, sourceSpan }` |
| `supertypes` | frontmatter `relationships` entry with `type: specializes` | `{ target, sourceSpan }`, `target` verbatim |
| `abstract` | frontmatter `abstract: <bool>` | `{ value, sourceSpan }` |
| `fieldFeatures` | `## Properties` typed table columns `Presence`, `Subsets`, `Redefines`, and the link columns of [CR-002](#cr-002-plat-3330-links-of-one-field) | `{ field, presence?, subsets?, redefines?, links?, sourceSpan }`, `links` a list of `{ verb, targets }` in column order, `targets` a `SemanticId[]` in cell order |
| `operationFrames` | `Modifies:`, `Creates:`, `Deletes:` lines under an operation, with its `Pre:` and `Post:` ids | `{ operation, pre, post, modifies, creates, deletes, sourceSpan }` |
| `population` | table `Type` (required) and frontmatter `extent: closed\|open` | `{ extent, extentSpan, members: [{ type, sourceSpan }] }` |
| `values` | table `Value \| Description` (`Value` required) | `{ value, doc?, sourceSpan }` |
| `states` | table `State \| Description` (`State` required) | `{ value, doc?, sourceSpan }` |
| `transitions` | table `From \| To \| Trigger \| Guard \| Emits` (`From`, `To`, `Trigger` required) | `{ from, to, trigger, guard?, guardExpression?, emits?, sourceSpan }`, `guard` a clause id and `guardExpression` an opaque inline `Expression` ([FR-071](./FR-071-clause-and-operation-extraction.md), "Inline expressions"), never both; `emits` one `SemanticId` (the module types a transition's `emits` as a single `SemanticId`) |
| `steps` | table `Step \| Kind \| Consumes \| Emits \| Description` (`Step`, `Kind` required) | `{ name, kind, consumes?, emits?, doc?, sourceSpan }`, `consumes` and `emits` each a `SemanticId[]`, in cell order |
| `members` | table `Member \| Multiplicity` (both required) | `{ target, multiplicity, sourceSpan }` |
| `vocabulary` | table `Term \| Description` (`Term` required) | `{ term, doc, sourceSpan }` |
| `part` | table `Owner \| Declared Type \| Multiplicity` (all required), one row | `{ owner, declaredType, multiplicity, sourceSpan }` |
| `port` | table `Owner \| Direction \| Interface \| Multiplicity` (all required), one row | `{ owner, direction, interfaceType, multiplicity, sourceSpan }` |
| `connection` | table `Source \| Source Multiplicity \| Target \| Target Multiplicity \| Direction` (`Source`, `Target`, `Direction` required), one row | `{ sourceEnd, targetEnd, flowDirection, sourceSpan }`, each end `{ type, multiplicity? }` |
| `allocation` | table `Source \| Target` (both required), one row | `{ sourceElement, targetElement, sourceSpan }` |
| `featureOrder` | table `Feature \| Kind` (both required) | `{ name, kind, sourceSpan }`, in row order |
| `dimension` | table `Base` (required), one row | `{ base, sourceSpan }`, `base` a boolean |
| `terms` | table `Dimension \| Exponent` (both required) | `{ dimension, exponent, sourceSpan }`, `dimension` a `TypeRef` `{ target }` resolved as a dimension token, `exponent` an integer, in row order |
| `unit` | table `Dimension \| Target \| Scale \| Offset` (`Dimension`, `Scale`, `Offset` required, `Target` optional), one row | `{ dimension, target?, scale, offset, sourceSpan }`, `dimension` and `target` each a `TypeRef` `{ target }` (`dimension` resolved as a dimension token, `target` as a unit token), `scale` and `offset` canonical rational strings |
| `stages` | table `Stage ID \| Order \| Name \| Value` (`Stage ID`, `Order`, `Name`, and `Value` required) | `{ id, name, order, value, sourceSpan }` in authored row order; `id` is authored, stable, and never derived; `order` is a positive integer contiguous from 1 in row order; `value` is preserved as authored |
| `stage_capability_bindings` | table `Stage ID \| Capability \| Process` (all required) | `{ stageId, capability, process, sourceSpan }`; `stageId` resolves to a stage in this artifact; `capability` and `process` resolve through the supplied indexed bundle |
| `stage_outcomes` | table `Stage ID \| Outcome ID \| Name \| Description` (all columns required) | Outcomes are attached to their stage by authored `Stage ID`; each is `{ id, name, doc, sourceSpan }` and preserves authored order; `doc` is required and non-empty; outcome IDs are unique within each stage, while the same ID may appear under different stages |

As with every FR-075 `model` member, engine JSON uses camelCase names
(`stageCapabilityBindings`, `stageId`); the table locator keys and source
module schema retain their authored snake_case names.

`owner`, `sourceElement`, `targetElement`, and a connection end's `type` are
semantic-core `SemanticId`s; `declaredType` and `interfaceType` are
`TypeRef`s. The keys of `part`, `port`, `connection`, and `allocation` other
than `sourceSpan` are also members of the declaration record the object
type's data schema validates, and so is `featureOrder`, as the list of its
entries' `name`s in row order.

`identity` and `displayName` are carried whenever `model` is present; they
declare no feature on their own.

`availability.model` is present exactly when the artifact declares at least
one model feature: a frontmatter feature, a Properties feature column, an
operation frame line, or any block under a section a declared
table owns, or any refused feature. It is `available` when no declaring
source failed, and `unavailable` with reason `entry-errors` listing the error
lines when a frontmatter feature, a model table, the Properties feature
columns, or an operation line carries an error or a refusal.

The specific cross-kind duplicate between a `dimension` and a `unit` table is
reported as `semantic.duplicate-section` but does not invalidate the earlier
table: its typed member remains in `model`, the later member is omitted, and
`availability.model` remains `available`.

> **CR-427 note (2026-11-26, PLAT-1947):** A cross-kind physical table
> duplicate is diagnostic-only for availability and preserves the earlier
> declaration. Dimension terms compare resolved identities for duplicates,
> and their canonical decimal exponents remain arbitrary-precision JSON
> integers.

Every `semantic.feature-not-extractable` diagnostic carries `sourceSpan`, the
span of the declaring line, and `section`: `frontmatter`, `preamble` (the
body before the first `##` heading), the `##` heading text, or
`Operations / <operation>`.

### CR-001 — PLAT-1919 enterprise value-stream declarations

The enterprise value-stream module needs typed stages, capability bindings,
and stage-owned outcomes. Stage orders are unique and contiguous from 1 in
table row order. This amendment assigns those declarations to FR-075
and fixes the Markdown representation: one table under each of `Stages`,
`Stage Capability Bindings`, and `Stage Outcomes`, with the headers and
required columns listed above. Stage IDs and outcome IDs are authored
identities and are never synthesized. A binding's stage reference is local to
the artifact; its capability and process references resolve against the
explicit bundle index. Outcomes attach to their stage by `Stage ID`, require a
non-empty Description, and use authored IDs that are unique within a stage.
An outcome ID may be reused by a different stage.

### CR-002: PLAT-3330 links of one field

A `## Relationships` row and a frontmatter relationship link a whole artifact.
Neither can say which *field* of the artifact a link concerns, for example that
one field of an entity holds a class of data that its other fields do not. This
change adds the feature `field-links`: a column of the typed `## Properties`
table that links each field to other artifacts by one verb.

- When `semantic.mappings` names `field-links`, the engine SHALL read a column
  after the typed header as a *link column* when its header, in lower case and
  with each space replaced by `_`, is a verb of the object type's
  `allowed_links` that the `edge_types` registry declares. `specializes` is
  never a link column. The engine names no verb of its own: the header
  `Carries` is a link column only in a type whose module allows `carries`.
- When `semantic.mappings` does not name `field-links`, a column that is not
  `Presence`, `Subsets` or `Redefines` SHALL keep its refusal
  (`semantic.invalid-model-cell` at the header), and so SHALL a header that is
  no allowed verb, or a repeated verb, under the token.
- A link column stands in any order with the other feature columns, and a table
  can have several, one for each verb.
- If a typed field table with a link column stands anywhere but in the one level
  2 section `## Properties`, then the engine SHALL refuse it with
  `semantic.feature-not-extractable` and `reason` `field-links`, because its
  links would reach no field.
- A link cell is empty or a comma-separated list. The engine SHALL resolve each
  item, with backticks stripped, as [FR-076](./FR-076-relationships-extraction.md)
  resolves a `Target`: an artifact `id` or an `ix://<org>/<repo>/<id>` identity,
  never a title, held to the `allowed_links` tokens of the verb.
- The engine SHALL carry one `links` element `{ verb, targets }` for each link
  cell that holds an item, in column order, on the field's `fieldFeatures`
  entry, with the resolved identities in cell order, each with its package in
  the spelling the artifact inventory declares. An empty cell adds no
  element, and a field with no feature has no entry.
- For an item whose target is in an imported artifact inventory with a source
  span, the engine SHALL emit one `resolvedReferences` entry, as FR-076 does.
- A failing item makes `fields` and `model` `unavailable`, as every other
  feature cell does, with one diagnostic per item at the row:

  | Check | Code | `reason` |
  |---|---|---|
  | The cell holds an empty item | `semantic.invalid-model-cell` | `empty-item` |
  | The item is a title, an unknown id, or an identity of a package that is neither the bundle's nor imported | `semantic.unknown-reference` | `target-not-id` |
  | The target satisfies no `allowed_links` token of the verb | `semantic.reference-kind-mismatch` | `target-not-allowed` |
  | The cell names one target twice | `semantic.duplicate-model-entry` | `repeated-reference` |

- When the context has no bundle index, the engine SHALL lower an item
  unchecked and emit one advisory `semantic.unresolved-target` with `reason`
  `no-bundle-index` at each such row, unless a row errs.
- When a link cell holds an item and the context has no relation vocabulary or
  no bundle package, the engine SHALL emit one advisory
  `semantic.unresolved-target` at the table header with `reason`
  `no-relation-vocabulary` or `no-bundle-package`, and report
  `availability.model` `unavailable` with that reason. `fields` stays
  available. Without a vocabulary the engine cannot tell which headers are
  verbs, so it reads every other header that has the form of a verb as one.

An item of a link column is also an edge of the artifact, from the artifact to
the target by the column's verb, for the declarations of
[FR-058](./FR-058-upward-trace-completeness.md) and the steps of
[FR-096](./FR-096-flow-rules.md). The edges are read from the same table as the
declared fields: a table that extraction doesn't read states none. The corpus edge set of
[FR-026](./FR-026-intra-spec-reference-resolution.md) and the path queries of
[FR-103](./FR-103-versioned-path-queries.md) do not hold it.

## Behavior

Manifest gating:

- The engine SHALL extract a frontmatter, column, or operation-line feature
  only when `semantic.mappings` names its token: `specializes` needs
  `generalization`, `abstract` needs `abstract-types`, each column needs
  `presence`, `subsetting`, or `redefinition`, and
  `Modifies:`/`Creates:`/`Deletes:` need `effect-frames`. `Pre:` and
  `Post:` are the FR-071 contract lines and need no token.
- The engine SHALL extract a model table only when a declared table locator
  owns the `##` section holding it (`under_section` equals the heading) and
  the table header conforms to the locator: the header is an ordered
  subsequence of `assert.columns` that contains every column not named in
  `assert.optional_columns`. Several locators may own one section.
- If an artifact declares a feature its manifest does not declare, then the
  engine SHALL emit the error `semantic.feature-not-extractable` at the
  declaring line with `reason` the feature name, `sourceSpan`, `section`, and
  a message naming the artifact path, the section, and the feature; the
  owning kind SHALL be `unavailable` and carry no entry. An artifact declares
  an undeclared table feature when:
  - a table whose header starts with one table key of the Outputs table and
    names only that table's columns sits under a section no declared locator
    owns, or before the first `##` heading;
  - a block (table, fence, or list) under a section a declared locator owns
    does not conform to any owning locator; the refusal names the first
    owning locator's feature at the block's first line;
  - a typed Properties table with feature columns sits before the first `##`
    heading.

Frontmatter:

- A `relationships` entry whose `type` is `specializes` SHALL yield one
  `supertypes` entry whose `target` is the entry's `target` string, at the
  line of the entry. A second entry with the same target is
  `semantic.duplicate-model-entry`; a non-string target is
  `semantic.invalid-model-cell`.
- `abstract` SHALL be a boolean; any other value is
  `semantic.invalid-model-cell` at its line.

Properties columns:

- When a table header is `Field | Type | Multiplicity | Constraints`
  followed by one or more of `Presence`, `Subsets`, `Redefines` (each at
  most one time, in any order), the engine SHALL read it as the FR-070 typed
  table and map each row's first four cells as FR-070 maps them.
- If a column after the typed four-column prefix is not `Presence`,
  `Subsets`, or `Redefines`, or repeats one, then the engine SHALL emit
  `semantic.invalid-model-cell` at the header line with `section`
  `Properties` and `sourceSpan`, and set `fields` `unavailable` with reason
  `invalid-feature-column`; the table is not read as any other form.
- A `Presence` cell SHALL be `required` or `optional`; a `Subsets` cell a
  comma-separated list of `Identifier`s; a `Redefines` cell one `Identifier`.
  An empty cell declares nothing. Any other value is
  `semantic.invalid-model-cell` at the row and fails the `fields` kind as a
  row error does.
- A row with at least one non-empty feature cell SHALL yield one
  `fieldFeatures` entry, in row order.

Operation lines:

- `Modifies:`, `Creates:`, and `Deletes:` SHALL each list comma-separated
  names, each an `Identifier` or a dotted path of `Identifier`s; any other
  name is `semantic.invalid-model-cell` at the line. A second line of the
  same key is `semantic.duplicate-operation-line`.
- An operation carrying at least one `Modifies:`, `Creates:`, or `Deletes:`
  line SHALL yield one `operationFrames` entry spanning its heading line,
  whose `pre` and `post` list the ids of its FR-071 `Pre:` and
  `Post:` lines. Frames carry clause-id references only: for a `Pre:` or
  `Post:` line that FR-071 classifies as an inline expression, the frame's
  `pre` or `post` is EMPTY, and the engine SHALL NOT comma-split the
  expression line into ids (CR-199).

Tables:

- A `Value`, `State`, `Step`, `From`, `To`, or `Trigger` cell SHALL be an
  `Identifier`; a `Description` cell is carried verbatim, and an empty one
  is absent.
- A `Kind` cell SHALL be one of `command`, `event`, `decision`,
  `compensation`, `wait`. A `steps` `Consumes` or `Emits` cell SHALL
  list comma-separated references, and a `transitions` `Emits` cell SHALL
  hold at most one; each is resolved by "Declaration references" below to a
  `SemanticId`. An empty cell is absent. No cell is carried as a raw string.
- A cell of a column the header omits under `optional_columns` is absent.
- A transition `From` or `To` that names no `states` entry of the artifact
  is `semantic.unknown-state`, checked only when the `states` table carries
  no error or refusal; a `Trigger` that names no operation of the
  artifact is `semantic.unknown-trigger`; a `Guard` cell that is one
  `Identifier` is a clause-id reference and, naming no invariant clause, is
  `semantic.dangling-clause-ref`. Any other non-empty `Guard` cell is one
  inline expression under the FR-071 rules (CR-199): carried as
  `guardExpression` with its text, span and `kind: "expression"`, with the
  advisory `semantic.expression-unchecked` and the `model` kind lossy,
  and with no syntax check, no name resolution and no declaration-reference
  resolution. The cell's `text` and span follow FR-071 (unescaped `\|`, one
  outer backtick pair stripped, span over the source bytes). A `Guard` is not a "Declaration references" item: it needs no
  bundle index, and its presence neither adds nor removes the
  `no-bundle-index` outcome of the same table's `Emits` cells. An expression
  of a row whose table is refused is omitted with the whole `model`.
- A `Multiplicity` cell SHALL map as the FR-070 multiplicity cell; a `Type`
  cell SHALL resolve as the FR-070 type cell.
- A population has one `extent`, `closed` or `open`, authored as frontmatter
  `extent:`; its members carry no multiplicity. `extent` is a population
  feature, declared by the object type's `population` table locator. An
  absent `extent` beside a `Type` table, a value other than `closed` or
  `open`, or an `extent` on an artifact with no `Type` table is
  `semantic.invalid-model-cell` at the `extent` line (the table line when
  absent), and the owning kind is `unavailable`. Under a module that
  declares no `population` table, a frontmatter `extent` is
  `semantic.feature-not-extractable` with `reason` `population` and
  `section` `frontmatter`.
- A table whose header is `Type | Extent` is the retired per-member
  population shape. Under any manifest, including one whose `population`
  locator still lists the `Extent` column, it is
  `semantic.feature-not-extractable` with `reason` `population` at its
  header line, with a message naming the `Type` table and the frontmatter
  `extent`; no entry is extracted and the owning kind is `unavailable`.
- A second entry with the same `Value`, `State`, `Step`, `Term`, `Member`,
  or `Type` in one table is `semantic.duplicate-model-entry`.
- Any other cell error is `semantic.invalid-model-cell` at the row.
- A second declared table of the same feature in one artifact is
  `semantic.duplicate-section` at its header line and fails that feature.
- A row outside every table
  ([FR-010](./FR-010-query-api.md#row-outside-every-table)) in a section that a
  declared table locator names is `semantic.row-outside-table` at the row, with
  `reason` the feature of the section's first locator, and fails that feature,
  also when the section is extracted as text besides.

Declaration references:

A *reference item* is one comma-separated item of a `Consumes` or `Emits`
cell, trimmed of surrounding whitespace, with backticks stripped.
The engine SHALL resolve each reference item to the `SemanticId` of the
declaration it names.
The engine SHALL NOT carry the item text.
 The `Target` of an FR-076 typed-key
row resolves to the same `SemanticId` for the same declaration
([FR-076](./FR-076-relationships-extraction.md)); that sameness is claimed
for declaration references only, and the FR-070 `Type` cell identity
`ix://<org>/<repo>/type/<token>` is unchanged.

- Identity: the `SemanticId` is `ix://<package>/<id>`, `<id>` the artifact's
  frontmatter `id`, `<package>` the bundle's package, else the source
  identity's package (the FR-076 rule). With neither package known, the
  engine SHALL treat the item as the no-bundle-package state below.
- Fields read: the engine SHALL join `BundleIndex.artifacts` (`id`, `object`)
  to `BundleIndex.objects` (`id`, `names`) by `id`, so each declaration has
  an `id`, its names (`id`, `title` and `name`) and its object type. The
  extracted artifact's own frontmatter `id`, `title`, `name` and `object`
  always count as a declaration of the bundle, so an item naming the artifact
  itself resolves to it when its object type is admitted. No other index
  field is read.
- Candidates: the engine SHALL collect together every distinct declaration
  (by `id`) whose `id` equals the item and every declaration whose `title` or
  `name` equals the item (exact, case-sensitive); one declaration authored in
  two forms under one `id` is one declaration. There is no precedence
  between an `id` match and a name match.
- An item in the form `ix://<org>/<repo>/<id>` is resolved by the shared
  resolver as an FR-076 `Target` is and is never matched by name. An
  identity in an imported package has no object type and is admitted
  unchecked, as FR-076 admits it.
- Admission: the admitted declarations of a cell are read from module data,
  in this precedence. First, the object type's construct `references` entry
  for the model member holding the cell (`transitions` for a `Transitions`
  `Emits` cell, `steps` for a `Steps` `Consumes` or `Emits` cell), whose
  tokens are roles, so a declaration is admitted when its object type
  carries one of them (spec-objects-business: `state_machine` declares
  `transitions: [event-like]`, `process` declares `steps: [event-like]`, and
  `event` carries `event-like`). Second, when the construct declares no
  entry for the member, the object type's `allowed_links` entry for the verb
  named by the column (`emits` for `Emits`, `consumes` for `Consumes`), each
  token `*`, an object type or a role, as FR-076 applies them. Third, when
  the module declares neither, every declaration is admitted. The first
  declaration found wins and the later sources are not consulted. The engine
  names no object type or role of its own. Both sources are read from the
  context's `RelationVocabulary` (roles, `allowed_links`) and construct
  references; a context without them admits every declaration. A bundle
  declaration with no object type satisfies only `*` or an unrestricted cell.
- Outcome, per item, after the candidates not admitted are removed: exactly
  one declaration resolves; none, where the item named no candidate at all,
  is `semantic.unknown-reference` at the row with `reason` `unknown-name`;
  none, where it named one or more candidates of no admitted type, is
  `semantic.reference-kind-mismatch` at the row; more than one distinct
  declaration is `semantic.ambiguous-reference` at the row naming at least
  two ids. An item that is the `id` of a candidate of a non-admitted type
  and the title of a candidate of an admitted type resolves to the latter.
- A cell whose items resolve to the same identity twice (`OrderPlaced, EV-001`
  naming one event) is `semantic.duplicate-model-entry` at the row with
  `reason` `repeated-reference`. An empty item (`A,,B`, a trailing comma) is
  `semantic.invalid-model-cell` at the row with `reason` `empty-item`. A
  `transitions` `Emits` cell with a second item is
  `semantic.invalid-model-cell` at the row with `reason`
  `too-many-references`.
- No bundle index: this is one state with one definition, shared with
  [FR-076](./FR-076-relationships-extraction.md) Inputs: `BundleIndex.artifacts`
  is absent or empty, whatever `objects` holds, and the extracted artifact's
  own entry does not make it non-empty. A bundle that lists only the
  extracted artifact is indexed. When the state holds, the engine SHALL emit the advisory
  `semantic.unresolved-target` at the row with `reason` `no-bundle-index`,
  once per row holding a reference item. It SHALL set `availability.model`
  `unavailable` with reason `no-bundle-index` and omit `model`, with no raw
  text and no placeholder in the record. No bundle package: the same, with
  reason `no-bundle-package`. An advisory is not an error, so per-document
  validation (`validate_document`) keeps passing.
- Every error of this section carries `code`, severity `error`, `reason`
  where stated, the row's `sourceSpan`, and a message naming the artifact
  path, the section, the feature and the item. Each makes `availability.model`
  `unavailable` listing the error lines, and `model` is omitted, as for any
  other model error.
- The engine specifies no fallback for an unresolved item: not a raw string,
  not a placeholder identity.

> **CR note (PLAT-8):** This replaces the original per-member `Type | Extent`
> multiplicity table with QSpec's population shape (QSpec FR-153, FR-208;
> filament-core-data#196): one population-level `extent` and member types that
> carry no multiplicity.

Dimension and unit tables:

- The engine SHALL extract a `dimension`, `terms` or `unit` table under the
  rules of Manifest gating. An artifact SHALL declare at most one `dimension`
  table, at most one `terms` table and at most one `unit` table, and SHALL NOT
  declare both a `dimension` table and a `unit` table (a dimension artifact and
  a unit artifact are different object types). The second table of one feature
  is `semantic.duplicate-section` at its header line, as for any feature; when
  a `dimension` table and a `unit` table are both declared, the later one is
  `semantic.duplicate-section` at its header line, and the engine extracts the
  earlier table's kind and omits the later's.
- A `dimension` or `unit` table SHALL hold exactly one row. A table with no
  row is `semantic.invalid-model-cell` at its header line; each row after the
  first is `semantic.duplicate-model-entry` at that row.
- A `Base` cell SHALL be `true` or `false`; any other value is
  `semantic.invalid-model-cell` at the row.
- The engine SHALL resolve a `Dimension` cell (an `Identifier`) of a `terms`
  row or a `unit` row as a *dimension token*, and a non-empty `Target` cell
  (an `Identifier`; an empty cell leaves `target` absent, a root unit) as a
  *unit token*, by the rules of
  [FR-070](./FR-070-typed-properties-extraction.md) "Unit and dimension
  tokens", which this requirement does not restate: a bare token or a
  qualified token `<org>/<repo>::<Name>`, matched by artifact `id` first and
  then by `names` (title or frontmatter `name`) among the own bundle and the
  imported packages' artifacts, the matched artifact's frontmatter `object`
  being `dimension` for a dimension token and `unit` for a unit token. A match
  maps to `ix://<package>/type/<Name>` (`<package>` the owner of the matched
  artifact, `<Name>` its `id`), so dimensions of two owners stay two
  identities. Token resolution relates no two dimensions: an equivalence
  between dimensions of two owners is declared by the unit of compilation
  (QSpec FR-142 "Dimension equivalence") and carried by FCD FR-146's
  `dimensionEquivalences`, never inferred from a token match. A token that
  names no artifact of the required object type maps to the placeholder
  `ix://<org>/<repo>/unresolved/<Token>` (`<Token>` the `Identifier` the token
  names) with the advisory `semantic.unresolved-type` (`reason`
  `no-bundle-index`, `unknown-token` or `import-unresolved`, one per token in the precedence FR-070 rule 5 states)
  at the row, and the owning kind stays `available` with `lossy` true; two
  artifacts matching one token are the error `semantic.ambiguous-type` naming
  both, which fails the kind as a row error does. A token that is neither an
  `Identifier` nor a qualified token is `semantic.invalid-type-token`.
- An `Exponent` cell SHALL be a canonical integer: `0`, or an optional `-`
  then a non-zero digit followed by digits; any other value is
  `semantic.invalid-model-cell` at the row. A second `terms` row naming the
  same resolved target is `semantic.duplicate-model-entry`.
- A `Scale` or `Offset` cell SHALL be a canonical rational string: an
  integer in the `Exponent` form, or `n/d` with `n` a non-zero canonical
  integer, `d` an integer of at least 2 in canonical form, and `n` and `d`
  coprime. `1/1000`, `-3/2`, `0` and `-3` are canonical; `2/4`, `1/1`, `-0`,
  `0/5`, `01/3` and `1.5` are `semantic.invalid-model-cell` at the row.
- The engine checks each cell and each table of one artifact, and extracts a
  self-targeting unit, a unit cycle, a zero `Scale` and a base dimension that
  has a `terms` table unchanged, because those rules concern the graph of all
  the dimension and unit artifacts of a document. Those rules (a base dimension
  without terms, ascending terms, cycles, a nonzero scale, a target of the
  same dimension, one root per dimension) are specified once, with their
  diagnostics, as the reader rules of `agent-ix/filament-core-data` FR-146
  "Dimensions" and "Units" (`agent-ix.semantic-ir.INVALID_UNIT_GRAPH`), which
  apply to the document the frontend lifts from these extracted values; this
  engine specifies no second copy.
- The engine SHALL carry the rows in the entries of the Outputs table in row
  order and SHALL NOT compute, reduce or compare any dimension or unit.

Systems-model tables:

- An artifact SHALL declare at most one of the `part`, `port`,
  `connection`, and `allocation` tables; a second is
  `semantic.duplicate-section` at its header line.
- A `part`, `port`, `connection`, or `allocation` table SHALL hold exactly
  one row. A table with no row is `semantic.invalid-model-cell` at its header
  line; each row after the first is `semantic.duplicate-model-entry` at that
  row.
- An `Owner`, `Source`, or `Target` cell SHALL name an object `id` (an
  ASCII letter, then ASCII letters, digits, or `_`) or an
  `ix://<org>/<repo>/<id>` identity; an allocation `Source` MAY instead name
  `<id>/<member>` or `ix://<org>/<repo>/<id>/<member>`, `<member>` an
  `Identifier`. Any other value, an empty cell or a hyphenated id included,
  is `semantic.invalid-model-cell` at the row. A bare `id` lowers to
  `ix://<package>/<id>`, `<package>` the bundle's package, else the
  module's.
- The cell resolves as an FR-076 relationship target does, through the one
  shared resolver: an own-package `id` SHALL resolve to the artifact itself
  or to a bundle artifact, and an identity in a package the module imports
  resolves unchecked. An own-package `id` no bundle artifact carries, or an
  identity in a package the module does not import, is
  `semantic.unknown-reference` at the row. A bundle with no artifacts lowers
  an own-package cell unchecked with the advisory
  `semantic.unresolved-target`, reason `no-bundle-index`, emitted only when
  the row lowers. The `<member>` of `<id>/<member>` is not checked when the
  identity is imported or unchecked (no bundle index).
- A resolved bundle artifact SHALL have an object type the cell admits. A
  part `Owner` names any declared object type but a `part`, `port`,
  `connection`, or `allocation` — those four have no owner effective type
  (QSpec FR-152) — and a declarer with no object type at all is also
  refused. A port `Owner` and an allocation `Target` name a `part`; a
  connection `Source` or `Target` names a `port`; an allocation `Source`
  names a `part`, a `port`, or by `<id>/<member>` any declared object type
  but the same four systems-record kinds a part `Owner` refuses — an
  operation belongs to a type (QSpec FR-152's "effective view"), and a
  systems record structurally declares no `## Operations` section, so it
  never has a member to name. A declarer of no object type at all, or one
  of those four kinds where the role refuses them, is
  `semantic.reference-kind-mismatch` at the row. An imported or unchecked
  identity's object type is not checked.
- An allocation `Source` of `<id>/<member>` names an operation the `<id>`
  bundle artifact declares: `<member>` SHALL be one of its
  `BundleArtifact.operations`, checked only once `<id>`'s object type has
  passed the kind check above. A `<member>` the artifact does not declare
  is `semantic.unknown-reference` at the row.
- A part `Owner` SHALL NOT name the part itself; one that does is
  `semantic.reference-kind-mismatch` at the row.
- The declaration record SHALL carry at most one systems-model record; a
  `SemanticExtraction` holding more than one (e.g. deserialized with both
  `model.part` and `model.port`) makes `declaration()` and
  `declaration_record()` return an error.
- A `Declared Type` or `Interface` cell SHALL map as the FR-070 type cell,
  and a `Multiplicity` cell as the FR-070 multiplicity cell. A `Source
  Multiplicity` or `Target Multiplicity` cell maps as the FR-070 multiplicity
  cell when non-empty; an empty one gives the end no `multiplicity`.
- A port `Direction` cell SHALL be one of `in`, `out`, `inout`; a connection
  `Direction` cell one of `source-to-target`, `target-to-source`,
  `bidirectional`. Any other value is `semantic.invalid-model-cell` at the
  row.

Feature order:

- A `Feature` cell SHALL be an `Identifier` and a `Kind` cell one of `field`,
  `operation`; any other value is `semantic.invalid-model-cell` at the row. A
  second row with the same `Feature` is `semantic.duplicate-model-entry`.
- When the table carries no error, each row SHALL name a declared field (the
  FR-070 `fields`) or operation (the FR-071 `operations`) of the artifact, of
  its `Kind`. A row naming a declaration of the other kind is
  `semantic.feature-kind-mismatch` at the row; a row naming neither is
  `semantic.unknown-feature` at the row.
- Each declared field and operation SHALL have a row; one with no row of
  either `Kind` is `semantic.missing-feature` at the table's header line, so
  a row of the wrong kind yields only `semantic.feature-kind-mismatch`.
- A kind whose availability is `unavailable` is not checked: neither its
  declarations nor any row whose `Kind`, or the other `Kind`, it is.

General:

- If any model feature carries an error or a refusal, then the engine SHALL
  set `availability.model` to `unavailable` with reason `entry-errors`
  listing the error lines, and SHALL omit the whole `model` from the record.
- The engine SHALL NOT read a table as a model feature unless a declared
  locator owns its section and its header conforms to that locator.

> **CR-192 note (2026-11-08, agent-ix/quire-rs#444, PLAT-35):** the original text
> carried the `Emits` and `Consumes` cells as verbatim name lists, although
> the module types them `SemanticId`, so each frontend re-resolved the cell
> itself or kept a raw string. They now resolve through the bundle index by
> `id` or declared name, and an unresolved, ambiguous or repeated item is a
> refusal; with no bundle index the document keeps validating, the model is
> unavailable and nothing raw is carried. A transition's `Emits` is one
> `SemanticId`, as the module types it. Raw-name cells are not carried forward
> in any form. Affected criteria: FR-075-AC-5 (`emits` is no longer a name
> list; read it with AC-22) and the new AC-22..27. The admission tier now reads the module's construct `references`, which
> is a new context input (FR-075 Inputs); the Filament snapshot must carry it
> (a `agent-ix/filament-core-data` / `filament-core-service` dependency, with
> `agent-ix/filament-core-service#32` for the vocabulary), and ownership of the
> admitted types moves from the FCD frontend to this engine. Deferred, not specified here:
> `Event.source` and `NestedEntity.owner`. Superseded by quoin FR-123 and
> quire-rs FR-081 (PLAT-1370): an `event`'s `source` is read from a `## Source`
> section holding one inline id under the `record-sections` token, and `owner`
> is not extracted at all. It is the bundle-level single inbound composite edge
> of the artifact, and no `## Parent` section is read as its source.

> **CR-424 note (PLAT-1873):** Explicit imported-artifact inventories are
> authoritative for qualified references. An id absent from an indexed
> imported package is refused as `semantic.unknown-reference` with
> `unknown-id`; a found artifact's declared kind is checked against the
> admitting construct or `allowed_links` rule. Resolved entries expose both
> source loci in `resolvedReferences`, and wrong-kind diagnostics carry the
> target declaration's `targetSpan`. Older contexts with no imported artifact
> inventory retain their explicit unchecked-import behavior. No ambient
> module loading is added. Affected criteria: FR-075-AC-12 and AC-25.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-075-CON-1 | An artifact that declares no model feature SHALL yield a record byte-identical to the FR-072 record: no `model` key and no `availability.model` key. | Compatibility | Test |
| FR-075-CON-2 | The engine SHALL carry a reference item in the record only as the `SemanticId` of a declaration found in the bundle. | Correctness | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-075-AC-1 | Under `mappings: [generalization, abstract-types]`, an artifact with two `specializes` relationships and `abstract: true` yields two `supertypes` entries with verbatim targets and entry-line spans, `abstract` `{ value: true }` at its line, and `availability.model` `available`; a non-boolean `abstract`, a repeated `specializes` target (`semantic.duplicate-model-entry`), and a non-string target (`semantic.invalid-model-cell`) each set `availability.model` `unavailable` and omit `model`; clean frontmatter features beside a refused operation line also omit `model`. | Test |
| FR-075-AC-2 | Under `mappings: [presence, subsetting, redefinition]`, a typed table with `Presence`, `Subsets`, `Redefines` columns yields the FR-070 `fields` plus one `fieldFeatures` entry per row declaring a feature, with row spans; `availability.model` is `available`; a `Presence` of `maybe` yields `semantic.invalid-model-cell`, `fields` `unavailable`, and no `model`; an unknown or repeated feature column yields only `semantic.invalid-model-cell` at the header with `section` `Properties`; a typed feature table before the first `##` heading is refused with `section` `preamble`. | Test |
| FR-075-AC-3 | Under `mappings: [effect-frames]`, an operation with `Pre:`, `Post:`, `Modifies:`, `Creates:`, and `Deletes:` lines yields `pre`/`post` and one `operationFrames` entry at its heading; a second `Pre:` yields `semantic.duplicate-operation-line`; a dangling `Pre:` id yields `semantic.dangling-clause-ref`; a second `Modifies:` line yields `semantic.duplicate-operation-line`; a frame name that is not an `Identifier` path yields `semantic.invalid-model-cell`; each error sets `availability.model` `unavailable` and omits `model`. | Test |
| FR-075-AC-4 | A `population` artifact with frontmatter `extent: closed` or `open` whose object type declares a `Type` table extracts each member with its resolved `TypeRef` and row span and the population's single `extent`; a missing or invalid `extent`, or an `extent` with no `Type` table, is `semantic.invalid-model-cell`, and a retired `Type \| Extent` table is `semantic.feature-not-extractable` (Behavior) under any manifest. | Test |
| FR-075-AC-5 | Under declared table locators, `Values`, `States`, `Transitions`, `Steps`, `Members`, and `Ubiquitous Language` tables extract to their typed entries with row spans; a transition to an undeclared state yields `semantic.unknown-state`, an unknown trigger `semantic.unknown-trigger`, an unknown guard `semantic.dangling-clause-ref`, a repeated value `semantic.duplicate-model-entry`, an unknown step kind `semantic.invalid-model-cell`, and a second table under a declared section `semantic.duplicate-section`; `emits` is a `SemanticId` (AC-22); a failed `states` table suppresses `semantic.unknown-state`; a transitions table omitting its optional columns extracts, and one omitting a required column is refused; a mermaid fence and a bullet list under declared sections are refused with their section and line. | Test |
| FR-075-AC-6 | Each feature of AC-1..AC-5 authored under a manifest that does not declare it yields the error `semantic.feature-not-extractable` at the declaring line, with the feature as `reason`, `sourceSpan` of that line, `section`, and a message naming the artifact path and section, and the owning kind `unavailable` with no entry; a model table under an unowned section or before the first `##` heading is refused the same way, and so is a frontmatter `extent` under a module that declares no `population` table (`section` `frontmatter`). | Test |
| FR-075-AC-7 | An artifact declaring no model feature yields no `model` and no `availability.model`, every existing semantic case record is unchanged, and every record of AC-1..AC-6 validates against `semantic-v1.schema.json`. | Test |
| FR-075-AC-8 | A record carrying `model` carries `identity` with the frontmatter `id` and `displayName` with the frontmatter `title`, each spanning its frontmatter line. | Test |
| FR-075-AC-9 | `validate_document` and Filament extraction read a feature their module manifest declares (a mapping token or a `table_row` locator) and refuse one it does not; `validate_document` refusals name `<document>`, Filament refusals name the artifact path. | Test |
| FR-075-AC-10 | A Rust caller that builds `SemanticContext` with `with_body_extraction` and a typed `body_extraction` declaring a `Values` locator extracts the table, and the record equals the one `extract_semantic_json` returns for the same request; the same context without `with_body_extraction` refuses the table with `semantic.feature-not-extractable`. | Test |
| FR-075-AC-11 | `RequiredSections::from_extraction` over a typed `body_extraction` marks exactly the `Properties`, `Invariants`, and `Operations` headings a required locator (any primitive, including a fallback-chain member, under `under_section` or `after_heading`) sits under, wherever the locator is declared (`yield_pattern.match`, `yield_pattern.per_match`, or an `emit_edges` target), for a DSL authored as JSON with the module key names. | Test |
| FR-075-AC-12 | Under declared locators, a `part`, `port`, `connection`, and `allocation` table each extract to their typed entry with resolved `SemanticId`s, `TypeRef`s, multiplicities, direction, and row span; an empty end multiplicity cell, or end multiplicity columns the locator omits, give no end `multiplicity`; an allocation `Source` of `<id>/<member>` extracts when `<id>` declares the operation `<member>`; own-package `ix://` references resolve; an imported identity resolves unchecked only when the selected context has no imported artifact inventory for that package, and when that package has an explicit inventory the `id` must occur there and its declared object type is checked against the reference role; a resolved imported target with a `sourceSpan` yields `resolvedReferences[]` carrying both reference and target locations, while a wrong-kind diagnostic carries `sourceSpan` and `targetSpan`; an absent id in an explicitly indexed package yields `semantic.unknown-reference` with reason `unknown-id`, distinct from `semantic.reference-kind-mismatch`; a non-imported package yields `semantic.unknown-reference`; a name no bundle artifact carries, and an allocation `Source` `<id>/<member>` whose `<id>` artifact does not declare `<member>`, yield `semantic.unknown-reference`; a bundle with no artifacts lowers a name unchecked with the advisory `semantic.unresolved-target`, and a failing row carries no advisory; a part `Owner` naming a `part`, `port`, `connection`, `allocation`, or a declarer with no object type, a Port `Owner` or allocation `Target` naming a non-part, an allocation `Source` naming neither a part nor a port, and a part `Owner` naming the part itself each yield `semantic.reference-kind-mismatch`; a record holding more than one systems-model record makes `declaration_record()` return an error; an unknown port direction, an unknown connection direction, a hyphenated id, an empty table (at its header), and `<id>/<member>` in an `Owner` or a connection end each yield `semantic.invalid-model-cell`; a second row yields `semantic.duplicate-model-entry`; a second systems-model table yields `semantic.duplicate-section`; each error sets `availability.model` `unavailable` with no `model`; a locator's match key, not its columns, names the table it declares; an undeclared `Source \| Target` table is refused as `allocation`. | Test |
| FR-075-AC-13 | Under the published `@agent-ix/spec-objects-architecture` module, resolved as a dependency at test time (PLAT-901), `validate_document` of each of the `part`, `port`, `connection`, and `allocation` templates yields zero errors, and each declaration record carries exactly the keys its data schema requires. | Test |
| FR-075-AC-14 | Under a declared `Feature \| Kind` locator, an artifact with one field and two operations whose `Features` table interleaves them yields `model.featureOrder` in row order with row spans; its declaration record carries `featureOrder` as the names in row order and satisfies spec-objects-architecture's `Interface.json`. | Test |
| FR-075-AC-15 | A `Features` row naming no declared feature yields `semantic.unknown-feature`, a row whose `Kind` is not the declared kind `semantic.feature-kind-mismatch`, an unknown `Kind` `semantic.invalid-model-cell`, and a repeated `Feature` `semantic.duplicate-model-entry`, each at its row; a declared feature with no row yields `semantic.missing-feature` at the table header, and a wrong-kind row yields no `semantic.missing-feature`; each sets `availability.model` `unavailable` with no `model`. When `operations` is `unavailable`, rows naming operations as either kind and operations without rows yield no feature diagnostic. | Test |
| FR-075-AC-16 | Under a declared `Base` locator, an artifact whose `Base` table row is `true` yields `model.dimension` `{ base: true }` with the row span and `availability.model` `available`; `false` yields `base: false`; `yes`, an empty cell, a table with no row (`semantic.invalid-model-cell` at the header) and a table with multiple rows (`semantic.duplicate-model-entry` at every extra row) are each refused and fail the model kind with `entry-errors`; two `Base` tables in one artifact yield `semantic.duplicate-section` at the second table's header line. | Test |
| FR-075-AC-17 | Under a declared `Dimension \| Exponent` locator and a bundle with dimension artifacts `Length` (title `Length`) and `Time`, rows `Length \| 1` and `Time \| -2` yield `model.terms` of two entries in row order with `dimension` targets `ix://<org>/<repo>/type/Length` and `.../Time` and exponents `1` and `-2`; any canonical decimal exponent, including `9223372036854775808`, is emitted as an arbitrary-precision JSON integer; a row `Speed \| 1` where `Speed` is a unit artifact yields the placeholder `ix://<org>/<repo>/unresolved/Speed` with `semantic.unresolved-type` reason `unknown-token` and `lossy` true; `Length \| 01`, `Length \| 1.5` and `Length \| x` are `semantic.invalid-model-cell`; repeated rows resolving to the same dimension identity, including distinct aliases of that identity, are `semantic.duplicate-model-entry`; two dimension artifacts both titled `Length` give `semantic.ambiguous-type` naming both; a non-`Identifier` `Dimension` cell gives `semantic.invalid-type-token`. | Test |
| FR-075-AC-18 | Under a declared `Dimension \| Target \| Scale \| Offset` locator with `Target` optional, the row `Time \| s \| 1/1000 \| 0` yields `model.unit` `{ dimension: Time's identity, target: s's identity, scale: "1/1000", offset: "0" }` with the row span, where `s` is a unit artifact; a root row `Time \| \| 1 \| 0` yields no `target`; a locator without the `Target` column yields no `target`; `Scale` or `Offset` of `-3/2`, `-3` and `0` are accepted; rational components use canonical integer syntax and have no implementation-defined digit bound; `2/4`, `1/1`, `-0`, `0/5`, `01/3`, `1.5`, `1/0` and an empty cell are `semantic.invalid-model-cell` at the row; a `Target` naming a dimension artifact yields the unit-kind placeholder with `semantic.unresolved-type`; a table with no row or multiple rows is refused with `semantic.invalid-model-cell` at the header or `semantic.duplicate-model-entry` at every extra row as in AC-16; a unit whose target is itself, whose graph has a cycle or whose `Scale` is `0` extracts unchanged (the engine decides no unit-graph rule); under a qualified `Dimension` cell `acme/time-units::Time` and a qualified `Target` cell `acme/time-units::s` (both held by `importedArtifacts`) the row yields the identities `ix://acme/time-units/type/Time` and `ix://acme/time-units/type/s`, while the same bare cell `Time` held by both the own bundle and an imported package yields the own identity. | Test |
| FR-075-AC-19 | Under a manifest declaring none of the `Base`, `Dimension \| Exponent` and `Dimension \| Target \| Scale \| Offset` locators, an artifact carrying each table yields `semantic.feature-not-extractable` at the declaring line with `reason` `dimension`, `terms` or `unit`, `sourceSpan` and `section`, and no entry; an artifact declaring none of the three tables yields no `dimension`, `terms` or `unit` member and a record byte-identical to the FR-072 record. | Test |
| FR-075-AC-20 | Every record of AC-16..AC-19 validates against `semantic-v1.schema.json`, which lists `dimension`, `terms` and `unit` with `additionalProperties: false`; the Python binding and the Rust library return equal JSON values for each case; extraction of the same input twice is byte-identical. | Test |
| FR-075-AC-21 | Two `Base` tables, two `Dimension \| Exponent` tables, and two `Dimension \| Target \| Scale \| Offset` tables in one artifact each yield `semantic.duplicate-section` at the second table's header line; an artifact declaring a `Base` table and then a unit table yields `semantic.duplicate-section` at the unit table's header line, leaves `availability.model` `available`, and extracts `model.dimension` only, and a unit table then a `Base` table yields it at the `Base` table's header line, leaves `availability.model` `available`, and extracts `model.unit` only; a `Base` table with a `terms` table is accepted and extracts both. | Test |
| FR-075-AC-22 | Under a bundle with event artifacts `EV-001` titled `OrderPlaced` and `EV-002` titled `OrderShipped`, a `Transitions` row with `Emits` `OrderPlaced` yields `emits` `ix://<org>/<repo>/EV-001`; a `Steps` row with `Consumes` `OrderPlaced, EV-002` and `Emits` `OrderShipped` yields `consumes` `[…/EV-001, …/EV-002]` and `emits` `[…/EV-002]` in cell order; an empty `Emits` cell yields no `emits`; every `emits` and `consumes` value is an `ix://` identity and none equals its cell text; the record validates against `semantic-v1.schema.json`. | Test |
| FR-075-AC-23 | An `Emits` item `OrderLost` naming no declaration yields `semantic.unknown-reference` with `reason` `unknown-name` at the row; under a `state_machine` whose construct declares `transitions: [event-like]`, a `Transitions` `Emits` item `Order` naming only an `entity` artifact yields `semantic.reference-kind-mismatch`, and the same item under a `process` with only `allowed_links.emits: [event]` and no construct entry for `steps` yields it too; under a module declaring neither source the item resolves to the entity; each sets `availability.model` `unavailable` listing the row's line and omits `model`; the control (every item resolves) yields neither. | Test |
| FR-075-AC-24 | Two event artifacts titled `OrderPlaced` make an item `OrderPlaced` `semantic.ambiguous-reference` naming both ids; an event and an entity both titled `OrderPlaced` resolve the item to the event; one event authored in two forms under one `id` resolves with no diagnostic; an event with `id` `OrderPlaced` and another event titled `OrderPlaced` is `semantic.ambiguous-reference`; an item that is the `id` of an entity and the title of an event resolves to the event; an item in the form `ix://<org>/<repo>/EV-001` is resolved as FR-076 resolves a `Target` and never by name; an item naming the extracted artifact by its own title resolves to it when admitted, and is `semantic.reference-kind-mismatch` otherwise. | Test |
| FR-075-AC-25 | A cell `OrderPlaced, EV-001` naming one event twice yields `semantic.duplicate-model-entry` with `reason` `repeated-reference`; `OrderPlaced,,EV-002` and a trailing comma yield `semantic.invalid-model-cell` with `reason` `empty-item`; a `Transitions` `Emits` cell `OrderPlaced, OrderShipped` yields `reason` `too-many-references`; an imported-package `ix://` item resolves unchecked with no diagnostic only when that imported package has no artifact inventory in the explicitly supplied index; with an inventory, the named id resolves through that inventory, a missing id is refused as `semantic.unknown-reference` with `reason` `unknown-id`, and an imported declaration with no object type satisfies only an unrestricted cell; a declaration with no `object` is `semantic.reference-kind-mismatch` under `allowed_links.emits: [event]`; where a construct entry and an `allowed_links` entry both exist, the construct entry decides. | Test |
| FR-075-AC-26 | With a bundle whose `artifacts` is empty (whatever `objects` holds), a valid `Emits` cell yields one `semantic.unresolved-target` advisory with `reason` `no-bundle-index` per such row, `availability.model` `unavailable` with reason `no-bundle-index`, no `model`, no error, and `validate_document` of the artifact reports valid; with a bundle but no package and no source identity the same holds with `no-bundle-package`; a bundle listing only the extracted artifact is indexed, and an item naming another declaration is `semantic.unknown-reference` `unknown-name`. | Test |
| FR-075-AC-27 | `tests/fixtures/semantic/cases.json` carries, for each of transition `emits`, step `consumes` and step `emits`, a case with `issue_ref` `PLAT-35` asserting the resolved `SemanticId`, a case asserting the refusal, and a control asserting its `absent_diagnostic_reasons`; the Python binding and the Rust library return equal JSON for each. | Test |
| FR-075-AC-28 | A `Transitions` row whose `Guard` cell is `status != "captured"` yields `guardExpression` `{ kind: "expression", text, sourceSpan }` with the text byte-for-byte, no `guard`, the advisory `semantic.expression-unchecked`, `availability.model` `available` and lossy, and no `semantic.dangling-clause-ref`; a `Guard` cell that is an expression containing a comma is not split; a cell with an escaped pipe, `a \| b`, yields a `text` holding `a`, the pipe, and `b` (pipe unescaped) with a span over the source bytes (so the span is one byte longer than the text); an empty `Guard` cell yields neither key. | Test |
| FR-075-AC-29 | A `Guard` cell `captured` declared by no invariant yields `semantic.dangling-clause-ref` and no `guardExpression`; the same cell naming a declared clause yields `guard` and no expression; with no bundle index, a row with an expression `Guard` and a valid `Emits` yields the AC-26 outcome for `Emits` unchanged. | Test |
| FR-075-AC-30 | Under `mappings: [effect-frames]`, an operation with `Pre: x > 1 and y(a, b)` and a `Modifies:` line yields an `operationFrames` entry whose `pre` is empty (the expression is not comma-split into ids), while the same operation with `Pre: a, b` over declared clauses yields `pre` `[a, b]`. | Test |
| FR-075-AC-31 | With declared table locators for `Stages`, `Stage Capability Bindings`, and `Stage Outcomes`, stages retain their authored IDs, values, and source spans; their `order` values are unique and contiguous from 1 in row order; outcomes attach to the stage named by `Stage ID`, require a non-empty `Description` projected as `doc`, and preserve authored order; an outcome ID may repeat across different stages, but a repeated `(Stage ID, Outcome ID)` is `semantic.duplicate-model-entry` with reason `duplicate-stage-outcome-id`; capability and process references resolve to indexed SemanticIds; zero, malformed and gapped orders, missing local stages, unknown targets, wrong-kind targets, missing descriptions and same-stage duplicate outcome IDs produce stable diagnostics and make model unavailable. | Test |
| FR-075-AC-32 | (PLAT-3233) A row below a blank line in a declared `Steps` table yields `semantic.row-outside-table` at the row and `availability.model` `unavailable`, and no record key `steps` is copied; the same line in a section that no locator declares yields none. | Test |
| FR-075-AC-33 | (PLAT-3330) Under `mappings: [presence, field-links]` and a vocabulary whose type allows `carries: [label]`, a typed table with the columns `Carries` and `Presence` yields, for the row whose cell is `L-1, ix://<org>/<repo>/L-2`, a `fieldFeatures` entry with `links` `[{ verb: carries, targets: [<L-1>, <L-2>] }]` in cell order; a row with an empty cell and no `Presence` yields no entry; `fields` is the same as without the column; a header `Classified As` is read as `classified_as`; two link columns yield two elements in column order; the record validates against `semantic-v1.schema.json`. | Test |
| FR-075-AC-34 | (PLAT-3330) The table of AC-33 without the token, a column whose verb the type does not allow, a column `Specializes`, and a repeated link column each yield `semantic.invalid-model-cell` at the header, no `fields` and no `model`; the table before the first `##` heading, under `## 3. Properties` or under `### Properties` in another section is refused with `semantic.feature-not-extractable` and `reason` `field-links`. | Test |
| FR-075-AC-35 | (PLAT-3330) A title, an unknown id, a target outside the verb's tokens, a repeated target and an empty item each yield the code and `reason` of CR-002 at the row, and `fields` and `model` are `unavailable`. | Test |
| FR-075-AC-36 | (PLAT-3330) With no bundle index the items lower unchecked with one advisory per row; with no vocabulary or no package the links are left out with one advisory, `fields` stays `available` and `availability.model` is `unavailable` with that reason; with every link cell empty there is no advisory. | Test |

## Dependencies

- **Upstream**: [FR-069](./FR-069-semantic-module-contract-at-load.md), [FR-070](./FR-070-typed-properties-extraction.md), [FR-071](./FR-071-clause-and-operation-extraction.md), [FR-072](./FR-072-semantic-extraction-surface.md)
- **Downstream**: `agent-ix/filament-core-data#148` (domain package lift); `agent-ix/filament-core-data#154` (the extraction frontend drops its own cell resolution); `agent-ix/spec-objects-business` (manifest `mappings` and `table_row` locators; `Transition.emits` single `SemanticId`, `Process` step arrays); `agent-ix/spec-objects-foundation` (`dimension` and `unit` object types); `agent-ix/filament-core-data` FR-146 "Spec-bundle extraction"
