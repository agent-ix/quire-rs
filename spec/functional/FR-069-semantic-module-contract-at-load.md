---
id: FR-069
title: "Semantic module contract at load"
type: FR
verification_method: test
evidence:
  - kind: test_case
    ref: tests/it/semantic_contract.rs
relationships:
  - target: "ix://agent-ix/filament-core-data/spec/functional/FR-150"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-037"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-019"
    type: "implements"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-011"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-013"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-045"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-067"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-072"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-081"
    type: "requires"
    cardinality: "1:1"
---
# FR-069: Semantic module contract at load

## Description

When the loader reads a module manifest that carries a `semantic` block, or an
archetype (any of `artifact_types`, `object_types`, `archetypes`) whose `data_schema` uses the `{ schema }` reference form,
the loader SHALL apply the semantic module contract (`agent-ix/quoin` FR-070
and FR-073; `agent-ix/filament-core-service` FR-035-AC-13..15).

When a manifest is outside that contract, the loader SHALL fail the module's
archetypes with a `semantic.*` reason instead of loading an empty or
partial model.

When a manifest carries no `semantic` block, the loader SHALL load it exactly
as it does today.

> **CR note (PLAT-237):** The prose previously said "object type" throughout. The loader has always resolved `semantic.exports` against every archetype (`manifest.all_archetypes()`), as FR-069-AC-3 states, so the wording was corrected to "archetype" to match the code. Behavior is unchanged.

> **CR-205 note (PLAT-1299):** `SemanticFailure::reason()` formatted only `<code>: <message>`, so a refusal dropped the manifest location its `path` recorded. The reason now carries it (`<code>: <path>: <message>`); `ArchetypeLoadFailure` gains no field. FR-069-AC-14 asserts one refusal of each kind.

> **CR-425 note (PLAT-1874):** Reserve top-level `owner` frontmatter as note-level metadata from generic record projection, alongside the existing metadata keys. An explicit `frontmatter_field` locator may still project a nested frontmatter value into the typed record's `owner` property. The scalar note metadata and typed record property are distinct; validation failures for the typed property point to the mapped leaf.

> **CR-431 note (PLAT-1445, PLAT-1562):** A data-schema property may carry the Quire extension `x-quire-property-field-reference: true`. After ordinary schema validation, Quire requires each present marked member in the composed declaration record to be a string equal to a `name` in that record's typed `fields` array. A non-string value or missing row is a `semantic.record-invalid` finding naming the member. This is an opt-in schema contract; it does not infer references from member names or specialize validation to an object type. The value `"list"` asks the same and also requires the named row to hold a list. Any other value refuses the archetype at load, and so does any value in a schema position the check does not read, so neither a misspelling nor a misplaced marker can turn the check off. The Filament extraction API applies the same check and the same refusals. Affected criteria: FR-069-AC-52 to FR-069-AC-56.

> **CR (2026-12-23, PLAT-2562):** which references `semantic.data-schema-escape`
> refuses is stated once, in FR-013 "Files that a module names". This file listed
> only `..` and symlinks. Amends FR-069-AC-4 and AC-11; behavior is unchanged.

## Inputs

- `manifest.yaml` and the files under the module root (filesystem loader,
  [FR-013](./FR-013-archetype-loader.md)), or the inline parts supplied to
  `Registry::from_inline_parts`, where the `schemas` map also supplies every
  reference-form `data_schema` file keyed by its manifest-relative path.
- The `semantic` block's shape (`contract_version`/`package`/
  `exports`/`imports`/`import_types`/`targets`/`mappings`, including the target
  enum), from
  `agent-ix/filament-core-data`'s published `module-semantic-block.schema.json`
  (`schema/semantic/v1/`); the `legacy_forms` and `compatibility_posture`
  value sets are this engine's own contract, not drawn from that schema. The
  `import_types` key is added to that schema by the upstream change named in
  Dependencies; until that release the loader's block validation refuses it
  as `semantic.unknown-key`.
- The embedded semantic-core JSON Schema bundle,
  sourced from `agent-ix-semantic-schema` — a plain Cargo `git` dependency on
  `agent-ix/filament-core-data` (PLAT-948) — never a copy committed to this
  repository.
- The module-manifest schema (`MODULE_MANIFEST_SCHEMA`, whose
  `properties.semantic` is what `block_validator()` compiles), sourced from
  that same `agent-ix-semantic-schema` dependency's
  `semantic/v1/module-manifest.schema.json` — never a copy committed to this
  repository.

- For the Filament extraction API ([FR-045](./FR-045-filament-core-extraction-engine.md)):
  an optional `semantic` context on each `FilamentObjectType` snapshot,
  `{ contractVersion, package, exports, imports, importTypes?, mappings? }`, with the
  data schema already inline (producer: `agent-ix/filament-core-service#23`).

## Outputs

- A `SemanticModule` record on the loaded module: `contract_version`,
  `package`, `exports`, `imports`, `import_types`
  (empty when absent), `targets`, `compatibility_posture`, `legacy_forms`, and `mappings` (the named
  representation mappings, whose model feature tokens gate
  [FR-075](./FR-075-model-feature-extraction.md) extraction). The admitted key
  `sweep_report` is a Quoin install-time key; the loader accepts and ignores
  it.
- Per archetype: the resolved data schema and a compiled validator over the
  extracted record.
- When an object property of a resolved `data_schema` is marked with
  `x-quire-property-field-reference: true`, Quire validates its string value
  against the `name` members of the composed record's `fields` array. The
  value `"list"` also requires the named entry to hold a list.
- One `ArchetypeLoadFailure` per archetype of a refused module whose
  `reason` starts with the `semantic.*` code below, followed by the manifest
  path of the refusal (for example `object_types[entity].data_schema.schema`
  or `semantic.exports.ghost`) and the message, as
  `<code>: <path>: <message>`. A refusal with no manifest locus omits the
  path segment.
- Warning diagnostics for the advisory cases.

## Behavior

Refusals, in evaluation order:

- If `semantic.contract_version` is not `1.0.0`, then the loader SHALL refuse
  the module with `semantic.unsupported-contract-version` and read no other
  key of the block.
- A module declares no semantic-core version; the loader SHALL use the one
  embedded bundle.
- The loader SHALL validate the block against the module-manifest
  schema. If the block carries an unknown key, then the loader SHALL refuse
  with `semantic.unknown-key` naming the key. If `exports` names an
  undeclared type in the manifest's `artifact_types`, `object_types`, or
  `archetypes` sections, then the loader SHALL refuse with
  `semantic.export-undeclared` naming it. If `package` is not `<org>/<repo>`,
  then the loader SHALL refuse with `semantic.invalid-package` naming the
  value. If a target is outside the target registry, then the loader refuses
  with `semantic.unknown-target` naming the value.
  If `semantic.import_types` is not an object, a key is absent from
  `semantic.imports`, or a value is not an array, is empty, holds a non-string
  entry, an empty string, or a duplicate type name, then the loader SHALL
  refuse with `semantic.invalid-value`. The location is the unescaped package
  key with no index, `semantic.import_types.<org>/<repo>` (or
  `semantic.import_types` for a non-object); it is not the JSON-pointer form
  the schema-error mapping would build from the schema path, so the loader
  maps these refusals specially.
- For a reference-form `data_schema`, the loader SHALL resolve `schema`
  inside the module root (a reference that
  [FR-013](./FR-013-archetype-loader.md) "Files that a module names" refuses is
  `semantic.data-schema-escape`), read the bytes (absent:
  `semantic.data-schema-missing`), parse JSON
  (`semantic.data-schema-not-json`), and require `$schema`
  `https://json-schema.org/draft/2020-12/schema`
  (`semantic.data-schema-not-schema`). Each refusal SHALL name the path and
  the reason. The mixed form `{ schema, type }` is
  `semantic.data-schema-ambiguous`; the reference form on a manifest without
  a `semantic` block is `semantic.data-schema-reference-without-block`.
- The loader SHALL resolve every `$ref` of a referenced schema offline against
  an in-memory map of `$id` to document built from the module bundle's
  sibling files and the embedded semantic-core bundle; it SHALL NOT use filesystem or HTTP `$ref`
  resolution of the schema library, so the same path runs under the `wasm`
  feature. A semantic-core `$ref` resolves to the embedded bundle's file of
  that name whatever its version segment (`semantic.schema-ref-version` is
  removed); a `$ref` naming no shipped file with
  `semantic.schema-ref-unshipped`; a cycle in the reference graph with
  `semantic.schema-ref-cycle`; and a chain of `$ref`s through more than 128
  schema files, or a schema that nests deeper than 256 levels when each `$ref`
  is followed, with `semantic.schema-ref-depth`, because the schema library
  calls itself for each level. The levels are those of the longest path that
  enters each `$ref` target once, so schemas that name one another add no more
  than one way through them, however many they are.
  Where a group of schemas that name one another is entered in more than one
  place, the count is an upper bound of that length, so such a schema can be
  refused although its longest path is within the limit. Definitions (`$defs`,
  `definitions`) count only where a reference names them, and in drafts 4, 6 and 7
  a `$ref` hides what stands beside it, its `$id` too. A
  `$ref` to the document's own `$id` is a fragment, not a cycle.
- The resolver SHALL admit a `$ref` whose URL is under the schema base
  `https://schemas.agent-ix.org/<org>/<repo>/` of a package the module declares
  in `semantic.imports` (a declared-import reference) without following it into
  the module bundle and without fetching it. For the module's own compiled
  validator an admitted declared-import `$ref` is an opaque subschema that
  accepts any value; the provider's own schema is validated when the provider
  loads. A `$ref` outside the module bundle, semantic-core and the declared
  imports' schema bases still fails `semantic.schema-ref-unshipped`. Whether
  the `$ref` names a type the provider exports is a cross-module check, below.
- The type name of a `$ref` is its file name stem: the final path segment of
  the URL with a trailing `.json` removed and then a trailing `.schema`
  removed if present. A `#fragment` or `$defs` pointer after the file is
  ignored for the type name.
- The loader SHALL NOT rewrite, normalize, or dereference a referenced schema
  before validation.

Record field-reference validation:

- A schema property marked `x-quire-property-field-reference: true` declares
  that its instance value is a field name in the same composed record's
  `fields` array.
- The marker is read on the schemas reached from the root of the `data_schema`
  through `properties`, an `items` schema, `allOf`, `anyOf` and `oneOf`, at any
  depth, and through a `$ref` that the reference rule below follows. An `anyOf`
  or `oneOf` alternative is evaluated with the declared imports of the module
  and in its whole document, so a `$ref` in it keeps its meaning.
- If the extension is present, with any value, at another position that
  applies to the record, then the loader SHALL refuse the archetype with
  `semantic.invalid-value` at `<section>[<type>].data_schema`, naming the
  position. The other positions are:
  - the schema root, which describes the record and not a member;
  - a schema under another applicator keyword, such as `additionalProperties`,
    `patternProperties`, `prefixItems`, an `items` list, `if`, `then`, `else`,
    `not`, `contains`, `dependentSchemas` or `unevaluatedProperties`, and every
    schema below it;
  - a schema that a recursive `$ref` applies again below itself, because the
    marker is read at the first level only.
- If a schema document that the `data_schema` is compiled from holds the name of
  the extension, then the loader SHALL account for each reference on a schema
  that applies to the record, in one of three ways:
  - it follows a `$ref` to a JSON Pointer in the document that holds the `$ref`,
    percent-encoded or not, and a `$ref` whose absolute URL is that of a
    resolved document, with or without such a pointer;
  - it skips a declared-import `$ref`. That reference accepts any value, as the
    resolver rule above states, so a marker in the provider's schema is not read;
  - it refuses the archetype with `semantic.invalid-value` at
    `<section>[<type>].data_schema`, naming the extension, the nearest member
    and the reference.
- The loader refuses, under the preceding rule, each construct that it does not
  follow or that changes what a reference means:
  - a `$ref` with a relative URL, to an anchor, to an `$id` inside a document, or
    with a pointer that passes through a schema that has its own `$id`;
  - `$dynamicRef`, `$recursiveRef` and `$dynamicAnchor`;
  - an `$id` of any schema below the root of a document (`id` in a draft-04
    document), also of a schema that does not apply to the record, because it can
    give that schema the URL of another document. Every keyword other than
    `const`, `default`, `enum` and `examples` can hold a schema;
  - a `$schema` of any schema below the root of a document, because it can change
    which keywords of that schema have a meaning;
  - a resolved document whose `$id` is not the URL that references name it by;
  - a document that is not resolved and that the compiled validator reads itself,
    such as the target of a `file:` URL in an inline `data_schema`. This holds
    when that document, and not only a resolved one, has the name of the extension.
    The loader takes the document as the compilation of the validator read it, and
    does not compile a data schema again to find it.
- The two preceding rules hold for the whole of such documents. The name of the
  extension counts wherever it is a key, also as the name of a property or in a
  definition that nothing references. A reference to an anchor is refused on an
  unmarked member too. For a construct that is not on a schema that applies to
  the record, the refusal names the schema root as its position.
- In a module without a `semantic` block there is no declaration record, so the
  loader accepts `true` and `"list"` and no value is checked, while an unknown
  value of the extension is refused as below.
- A property whose name is `x-quire-property-field-reference`, and data under
  `default`, `const`, `enum` or `examples`, is not a marker. A definition that
  nothing in the `data_schema` references does not apply to the record, so a
  marker in it has no effect and is not refused.
- For every present marked instance member, validation SHALL require a string
  equal to the `name` of an entry in `fields`. An absent member remains subject
  to the ordinary schema's presence constraints; the marker does not require
  an optional member to be present.
- When a present member does not name a row, validation SHALL emit an error
  `semantic.record-invalid` at that member's source line, with a diagnostic
  naming the member and the value. The check SHALL run after record composition
  and SHALL NOT change the extracted record or ordinary JSON Schema behavior.
- A property marked `x-quire-property-field-reference: "list"` SHALL meet every
  rule above, and the entry it names SHALL hold a list: the `upper` bound of
  that entry's `type.multiplicity` is absent or greater than 1
  ([FR-070](./FR-070-typed-properties-extraction.md)). The `Multiplicity` cell
  of a table row and the bracket of a fence row both extract to that member,
  so both forms are read the same way. The type name does not make a row a
  list. For a row that is not a list, validation SHALL emit
  `semantic.record-invalid` at the member's source line, with a diagnostic that
  names the member and the value and says that the row is not a list.
- When more than one marker applies to a member through `$ref` or `allOf`, the
  validator SHALL apply each marker, reporting one finding for one cause.
- If the extension has a value other than `true` and `"list"` at a position
  where the marker is read, then the loader SHALL refuse the archetype
  with `semantic.invalid-value` at `<section>[<type>].data_schema`, naming the
  schema member and the value. `false` is refused too: a member that is not a
  reference omits the extension.
- For an object type with a `semantic` context, `extract_filament_core` SHALL
  apply the same check to the declaration record, reporting each finding as an
  `error` diagnostic `semantic.record-invalid` with the member's authored line
  as its locus. It SHALL refuse the object type, with no node, where the loader
  refuses the archetype.
- A schema property without this marker SHALL NOT be treated as a field-name
  reference based on its name or value shape.

Duplicate declaration authority, per module after its data schemas resolve:

- If a module names `relationships` in `semantic.mappings` and one of its
  object types declares in `body_extraction` a `table_row` locator whose
  match key equals a typed relation key of that object type, then the
  loader SHALL refuse the module with `semantic.duplicate-authority`.
  A typed relation key is a top-level `SemanticId[]` property of the type's
  resolved `data_schema` whose name is a verb in the type's `allowed_links`
  ([FR-076](./FR-076-relationships-extraction.md)). The trigger is the
  per-type locator under the module-level mapping token: a locator keyed
  `emits` on a type with no such key, or a module not naming `relationships`,
  is not refused.
- The failure shape is the existing `ArchetypeLoadFailure` per archetype of
  the refused module, with `reason` starting `semantic.duplicate-authority`
  followed by a message naming the module, the object type and the locator
  key.
- A match key is a locator's key in `yield_pattern.match` or
  `yield_pattern.per_match`, a fallback chain included, as
  [FR-075](./FR-075-model-feature-extraction.md) Inputs reads it.

> **CR-195 note (2026-11-08, agent-ix/quire-rs#435, PLAT-55):** "match key"
> was not defined here. It is the FR-075 term: a locator declared in either
> `yield_pattern.match` or `yield_pattern.per_match` declares its key, so a
> `per_match` locator keyed on a typed relation key is the same second
> declaration site and is refused the same way. Affected criteria:
> FR-069-AC-13.

Cross-module checks, after every module of a load has been read, in sorted
module-root order:

- If two loaded modules declare one `semantic.package`, then the loader SHALL
  refuse the later module with `semantic.duplicate-package` naming both.
- If two loaded modules export one semantic type name, then the loader SHALL
  refuse the later module with `semantic.duplicate-export` naming the type and
  both modules; type names are compared exactly, so spelling variants are a
  module concern; a refused module's exports do not count against later
  modules; no load order selects a definition (`agent-ix/quoin#338`,
  PLAT-214).
- A provider is loaded for an import when a loaded module, loaded without
  refusal, has a package identity equal to the import key and a version equal
  to the version `semantic.imports` declares. Otherwise the import is
  unchecked by every rule below, and `semantic.import-unresolved` applies.
- `semantic.import_types` is an optional sibling of `imports`:
  `{ "<org>/<repo>": ["TypeName", ...] }`, naming the types of an imported
  package the module uses. `imports` keeps its `{ package: exact semver }`
  shape; a manifest without `import_types` loads exactly as before.
- A key of `imports` or `import_types` SHALL be a package identity: an owner and
  one or more name segments, separated by `/`, each in lower case. Another key is
  refused with `semantic.invalid-value`.
- If an `import_types` entry names a type that the loaded provider's `exports`
  does not name, then the loader SHALL refuse the module with
  `semantic.unknown-import-type` (ERROR) at the locus
  `semantic.import_types.<package>` naming the package and the type.
- If the type name of a declared-import `$ref` in one of the module's own data
  schemas is not one of the loaded provider's `exports`, then the loader SHALL
  refuse the module with `semantic.unknown-import-type` at the locus
  `<section>[<type>].data_schema.schema` naming the package and the type.
- If a `semantic.imports` entry names a package that no loaded module provides
  at that exact version, then the loader SHALL emit the warning
  `semantic.import-unresolved` naming the package and the loaded versions;
  the module loads and its tokens from that import resolve as
  `unresolved` with reason `import-unresolved` ([FR-070](./FR-070-typed-properties-extraction.md)).
- If a package declared in `semantic.imports` is used by neither a `$ref` in
  the module's own data schemas nor an `allowed_links` target token matching a
  type listed for that package in `semantic.import_types`, then the loader
  SHALL emit the warning `semantic.unused-import` naming the package; the
  module loads. A matching target token counts as use even though it does not
  create a schema dependency or a type-level graph edge. Wildcard and role
  tokens do not count as imported type use.
- If the import graph has a cycle, then the loader SHALL refuse every module
  on the cycle with `semantic.import-cycle` naming the cycle. The type-level
  graph has nodes `<org>/<repo>#<Type>`, where a module's own `<Type>` is a
  type file of its schemas. A `$ref` in the module's own file `<X>` whose URL
  is under imported package Q's schema base and whose type name is Q's type
  file `<T>` gives the edge `<P>#<X> -> <Q>#<T>`; edges inside a provider come
  the same way from the provider's own emitted-schema `$ref`s. Every
  package-level import cycle is refused; the type-level graph only changes how
  the cycle is named: over the `<org>/<repo>#<Type>` nodes that form it only when the
  `$ref`-derived type-level edges themselves form a cycle, otherwise (including
  when such edges exist but form no type-level cycle, or a module on the cycle
  has no `$ref`s into it) over packages as the package graph defines it. Edges come from `$ref`s between type files, not from `import_types`
  lists.

Advisory cases:

- If a module with a `semantic` block declares an inline `data_schema` on an
  archetype, then the loader SHALL emit the warning
  `semantic.inline-data-schema`; without the block the loader SHALL emit
  nothing.

Filament extraction API:

- If a `FilamentObjectType` snapshot carries a reference-form `data_schema`,
  then the engine SHALL refuse the snapshot with
  `semantic.data-schema-unresolved-reference` and produce no node for that
  object type; the caller owning the registry resolves the schema.
- If a snapshot's `semantic.contractVersion` is
  unsupported, then the engine SHALL refuse the snapshot with the code above
  before any node is produced.

### CR-430 (PLAT-2229) Core record and profile selection

The optional top-level manifest field `core_record` pins the supported
CoreRecord version and an exact domain profile. The engine resolves both
from the same pinned offline dependency in inline and directory modules.

```yaml
core_record:
  version: 1.0.0
  profile: {owner: agent-ix/spec-objects-enterprise, id: enterprise, version: 2.0.0}
```

The engine embeds two enterprise profile versions. Version 2.0.0 admits the
generic information classification levels `public`, `internal`,
`confidential` and `restricted`. Version 1.0.0 still admits `staff` and
`leadership` so existing pins keep resolving.

The object's profile takes precedence, then the artifact's. Without either,
embedded v1 applies with local constraints. A resolved profile narrows the
classification string to its domain values and rejects metadata `audience`
with a rename diagnostic. The engine never converts either key.

Before compiling a document frontmatter or semantic declaration validator,
expand the core properties into the private root schema so that closure
accepts shared fields, including at a root reached through a schema reference.
Keep schema-valued restrictions on undeclared properties in force. A nested
instance using the same definition retains its authored closure.
For declaration validation only, include the shared values in the instance
without replacing explicitly owned payload values or reintroducing duplicate
keys. The exclusions in AC-34 govern public projection. Keep raw schemas,
nested schemas, FR-011 yields and the semantic extraction envelope intact.

### Frontmatter-owned record keys (PLAT-1441)

An archetype MAY declare, in `yield_pattern.match`, a locator keyed `K` with
`from: frontmatter_field` and `path: [P, ...]` ([FR-011](./FR-011-body-extraction-dsl.md))
where `K` is a property of the resolved `data_schema`. `K` is then a
**frontmatter-owned record key**. The engine knows no key name; the
declaration carries it. When `K` equals the single path segment `P` (an
existing frontmatter field), the projection is unchanged; only the FR-081
section rule changes.

- Before `data_schema` validation, registry-backed extraction SHALL project the
  value the locator resolves to the nested record key `K`, retaining its JSON
  type and source line, by the locator semantics of FR-011 and no others:
  - `multiple` defaults to `false`, so the value at the path is projected as
    authored and a list stays a list. With `multiple: true` the projection is the
    array of resolved values as FR-011-AC-21 defines, and `data_schema`
    validates that array.
  - A `regex` is applied as FR-011 "Per-locator `regex:` projection" defines: a
    non-match drops the value and `K` is absent; `data_schema` validates the
    projected value. An `assert` facet ([FR-033](./FR-033-locator-assert-facet.md))
    is evaluated as FR-033 defines and does not change the projected value.
  - A `path` of several segments resolves the nested frontmatter value; if any
    segment is missing, `K` is absent. The source line is that of the resolved
    leaf key.
- The authored key `P` SHALL NOT also be projected as an undeclared record
  property, so a closed `data_schema` does not reject the mapped key as
  undeclared.
- If frontmatter does not carry the path, then the record SHALL carry no `K`: the
  engine SHALL NOT default, derive or fill it, and an optional property
  validates as absent.
- An explicit `null` at the path is present, not absent: the engine SHALL
  project `K` as `null` and `data_schema` validates it, so a `null` where the
  schema does not allow it is a `semantic.record-invalid` finding.
- `data_schema` validates the projected value as any other record value: enum
  membership, `minItems`, `uniqueItems` and type. Each failure is a
  `semantic.record-invalid` finding that names the record property path and the
  offending value, located at the source line of `P`. An empty list, a
  duplicate member and a scalar where the schema requires a list are each
  refused; none is repaired.
- If one document authors both the mapped key `P` (with `P` different from `K`)
  and the literal key `K` in frontmatter, then the engine SHALL treat them as
  two frontmatter sources of `K` and emit `semantic.duplicate-record-key` by the
  rule below; the record carries no `K`.
- A FR-081 section under a frontmatter-owned key is not a source for
  `semantic.duplicate-record-key`. [FR-081](./FR-081-record-sections-extraction.md)
  governs it, and only when `record-sections` is enabled: the frontmatter value
  wins and the section is a `frontmatter-owned` diagnostic.

### Located record validation (PLAT-1476)

> **CR-420 note (PLAT-1519 item 1):** Registry-backed semantic extraction
> projects authored domain frontmatter into the existing nested
> `SemanticExtraction.record`, composing it with FR-081 section-extracted and
> semantic declaration values for `data_schema` validation. This adds no
> arbitrary top-level keys to the `semantic-v1` envelope. The separate `record_validation` schema
> continues to validate only the FR-011 yield record. This note supersedes the
> earlier statement that `data_schema` cannot validate authored fields from
> the document.

`validate_document` validates the *declaration record*
([FR-072](./FR-072-semantic-extraction-surface.md) /
[FR-075](./FR-075-model-feature-extraction.md) /
[FR-081](./FR-081-record-sections-extraction.md)) against the archetype's
resolved `data_schema`, reports its first error only, and does so only for a
resolved `object:` archetype. Quire composes authored domain frontmatter into
the existing nested `SemanticExtraction.record`, alongside semantic
declaration and FR-081 record-section values. Quire document and concept
metadata (`id`, `title`, `type`, `object`, `uuid`, `relationships`,
`description`, and `tags`) are not projected as record values; other authored
frontmatter keys are projected, including unknown keys so a closed
`data_schema` can reject them. Projected values retain their JSON types and
source lines. When multiple sources provide the same record key, Quire emits a
`semantic.duplicate-record-key` error at each later source occurrence,
naming the key and the source kinds of the earliest and later occurrences.
The key is omitted from the composed record, and the duplicate-source error
makes document validation invalid; `data_schema` validates the remaining
unambiguous record values. Source occurrences are ordered by document line.
No arbitrary top-level keys are added to the `semantic-v1` envelope. The record that
`body_extraction.yield_pattern` builds ([FR-011](./FR-011-body-extraction-dsl.md):
`extract::extract`) is a distinct yield record; the data-schema validation path
does not substitute it for the declaration record. A module can express
conditions over frontmatter values in `data_schema` when those values are part
of the declaration record. For conditions over yield-record values or fields
not present in the declaration record, a separate `record_validation` schema
is used. A data schema may also describe values absent from the yield record,
such as a `description` object with line spans, computed `provenance`, or rows
with a computed `line`; the declaration and yield records keep their distinct
keys and sources.

An archetype of a module with a `semantic` block MAY therefore carry a
`record_validation` object, a sibling of `data_schema` and independent of it:

```yaml
record_validation:
  schema: schemas/AnomalyFields.json   # the yield record's own schema
  locate_absence_at: status            # a key of yield_pattern.match
```

- `schema` is a module-relative path resolved, escape-checked and `$ref`-resolved
  under the same rules as a reference-form `data_schema` (AC-4, AC-5, with the
  refusal path `<section>[<type>].record_validation.schema`). Property names in
  it are the archetype's `yield_pattern.match` keys verbatim; the engine
  performs no name mapping. `data_schema` validates the composed declaration
  record, while `record_validation` validates the yield record; the two schemas
  remain independent.
- `locate_absence_at` is required and SHALL name a key of the archetype's own
  `yield_pattern.match`. The engine knows no archetype, field or key name; the
  declaration carries them.
- The **yield record** is the record FR-011 defines for the document and
  nothing else: the value of `extract::extract` over the archetype's
  `yield_pattern.match` (strings as FR-011 projects them; a `table_row` is its
  `column` cell, or the row's cells joined by tabs; the first value unless
  `multiple: true`; `regex` projection and placeholder dropping as FR-011
  defines). This requirement redefines none of it.
- **Layer and entry points.** The check runs for the archetype resolved by the
  frontmatter `type:` (an `artifact_types` entry, which is how Anomaly is
  dispatched) and for the `object:` archetype when that also declares
  `record_validation`, in the registry-backed entry points
  (`validate_document_in_registry`, and the bundle path that calls it, which bridges each finding with its line per [FR-049](./FR-049-verification-reference-integrity.md)). The
  type-only `validate_document` runs no record check, as today.
- **When it runs.** If extraction aborts because a `required: true` locator
  located nothing, no yield record exists and no `semantic.record-invalid`
  finding is raised; the locator's own missing-value finding is the report. If every `match` locator is
  optional and none located a value, FR-011 yields no record and the empty
  record is validated, so a `required` property is still reported (at the first
  line of the document when the `locate_absence_at` locator located nothing).
- **Every error.** Each error of the validator over the yield record is one
  finding whose reason is `semantic` (the FR-072 finding reason) and whose
  message begins with the code `semantic.record-invalid`, naming the schema path
  and the keyword's message, in the validator's error order (identical across
  runs). A bundle reports the same reason token.
- **One defect, one finding.** A record error whose property already has a locator finding in the same run (an
  `assert` failure, such as `choices`, on that key) is not reported again. The property of a `required` error is the key it names (the error sits at the record root, so it has no first path segment); the property of any other error is its first path segment. Both are match keys. A
  conditional absence has no locator finding, because its locator is
  `required: false`, and is reported.
- **Absence.** A `required` error (outright or from an `if`/`then`
  conditional) is located at the document line of the value the
  `locate_absence_at` locator located (the line per
  [FR-033](./FR-033-locator-assert-facet.md) AC-18). If that locator located
  nothing, the line is the first line of the document.
- **Present but invalid.** An error at a present property is located at the
  line of the value that became that record value. A `multiple: true` array
  element is located at the line of the value that became that element, after
  filtering (`regex`, missing `column` cell, dropped placeholders, fallback
  chain), because each located value carries its own line through filtering. A
  value with no line of its own (a nested path inside an object value) takes
  the line of its property's value. An error with no property of its own (the
  record root, `additionalProperties`, `unevaluatedProperties`) is located at
  the `locate_absence_at` line.
- **Load refusals.** `record_validation` is refused with `semantic.invalid-value`,
  in the AC-14 reason form, when it appears in a module without a `semantic`
  block; on an archetype whose `yield_pattern` has no `match` (none, or
  `iterate_over` only); with a key other than `schema` and
  `locate_absence_at`; with `schema` absent or unresolvable (the AC-4/AC-5
  codes at `<section>[<type>].record_validation.schema`); or with
  `locate_absence_at` absent, empty, not a string, or not a key of
  `yield_pattern.match` (at `<section>[<type>].record_validation.locate_absence_at`).
- An archetype without `record_validation` behaves exactly as before. A key
  that is present but `null` is not absent: the loader refuses it with
  `semantic.invalid-value` at `<section>[<type>].record_validation`, naming the
  archetype and that `record_validation` must be a mapping or omitted, as the
  authoritative module-manifest schema (`$defs/RecordValidation`, an object)
  does. The refusal precedes the no-`semantic`-block refusal. `where: null` on a
  `required_relations` entry is likewise refused (FR-058-AC-19). The same holds
  for the other keys of an archetype entry whose authoritative schema type is
  not null: `data_schema`, `body_extraction`, `frontmatter_schema_ref`,
  `grammar_ref`, `defaults`, `allowed_links` and `roles`
  authored as `null` are refused at `<section>[<type>].<key>` in the same form
  and are never read as absent (an absent `data_schema` would silently switch
  record validation off). `construct` is the one exception: FR-031-AC-7 carries it raw, so `construct: null` still loads as a null construct. A top-level `semantic: null` is refused as a
  `semantic` block that is not a mapping, not read as "no semantic block".

Allocation note: `agent-ix/quoin` FR-070 says Quire "applies the same
schema at artifact-validation time". This requirement applies it at
module load, so a broken block fails every archetype of the module rather
than every artifact; Quoin's install guard makes that unreachable for
installed modules, and hand-authored or inline modules fail loudly. The
divergence is recorded for Quoin to reconcile in wording; behavior is the
stricter of the two.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-069-CON-1 | The loader SHALL resolve schemas from the module bundle and the embedded bundle only, with no fetch of `https://schemas.agent-ix.org` and no read outside the module root. | Architecture | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-069-AC-1 | A module with a valid `semantic` block and a reference-form `data_schema` loads with a `SemanticModule` record and a resolved schema, and `validate_document` over an artifact of that type validates the extracted record against the resolved schema; a declared-import `$ref` in that schema is an opaque accept-any subschema. | Test |
| FR-069-AC-2 | `contract_version: 2.0.0` fails every archetype of the module with a reason starting `semantic.unsupported-contract-version` and no other `semantic.*` reason. | Test |
| FR-069-AC-3 | An unknown block key, an export of a type undeclared across `artifact_types`, `object_types`, and `archetypes`, `package: ix://agent-ix/x`, and `targets: [go]` each fail with their named code and value; an export declared under `artifact_types` loads. | Test |
| FR-069-AC-4 | A missing file, a non-JSON file, a file without `$schema`, and each form of reference that FR-013-AC-24 refuses each fail with their named code, path, and reason, a refused reference with `semantic.data-schema-escape`; `{ schema, type }` fails with `semantic.data-schema-ambiguous`. | Test |
| FR-069-AC-5 | A `$ref` to semantic-core `0.2.0` resolves to the embedded bundle's file with no version refusal; a `$ref` to an unshipped sibling, an `https://` `$ref` outside both bundles, and a two-file `$ref` cycle each fail naming the `$ref`; a `$ref` to the schema's own `$id` fragment loads cleanly; the same cases pass under `--no-default-features --features wasm`. | Test |
| FR-069-AC-6 | An inline `data_schema` on a type under a `semantic` block loads with the warning `semantic.inline-data-schema`; the same manifest without the block loads with no semantic diagnostic. | Test |
| FR-069-AC-7 | A Filament snapshot whose `data_schema` is the reference form is refused with `semantic.data-schema-unresolved-reference` and yields no node; the same snapshot with the schema inline and a `semantic` context extracts. | Test |
| FR-069-AC-8 | The embedded semantic-core bundle is complete and made of valid JSON Schema documents, sourced from the published `@agent-ix/semantic-core` package. | Test |
| FR-069-AC-10 | Two loaded modules with one `semantic.package` fail the later sorted root with `semantic.duplicate-package` naming both; an import no loaded module provides warns `semantic.import-unresolved` and still loads; a two-module import cycle fails both with `semantic.import-cycle`. | Test |
| FR-069-AC-11 | `Registry::from_inline_parts` with a reference-form `data_schema` resolves the file from the `schemas` map, applies the same `$ref` rules, and refuses with `semantic.data-schema-escape` a key that is not a plain relative path under [FR-013](./FR-013-archetype-loader.md) "Files that a module names". | Test |
| FR-069-AC-12 | A module whose `semantic` block lists `mappings` loads with those tokens recorded on its `SemanticModule`, in order; a block without `mappings` records an empty list. | Test |
| FR-069-AC-13 | A module naming `relationships` whose `process` type declares a `table_row` locator keyed `emits` (a typed relation key of its `data_schema`), under `yield_pattern.match` or `yield_pattern.per_match`, is refused: every archetype of the module fails with a reason starting `semantic.duplicate-authority` and naming the module, `process` and `emits`; the same module with the locator removed loads; a locator keyed `emits` on a type whose schema has no `emits`, and the same locator in a module not naming `relationships`, load. | Test |
| FR-069-AC-14 | Every `semantic.*` refusal reason has the form `<code>: <path>: <message>`, where `<path>` is the refusal's manifest locus and appears once (the message does not repeat it), or `<code>: <message>` when the refusal has no manifest locus (empty path). Covered kinds: an unknown block key names `semantic`, an undeclared export names `semantic.exports.<type>`, a mixed `data_schema` and a reference-form `data_schema` without a `semantic` block name `<section>[<type>].data_schema`, a missing schema file names `<section>[<type>].data_schema.schema`, and `semantic.duplicate-authority` names `<section>[<type>].body_extraction`. | Test |
| FR-069-AC-15 | Two loaded modules with different `semantic.package` values that both list one type in `semantic.exports` fail every archetype of the later sorted root with a reason starting `semantic.duplicate-export` naming the type and both modules, and the earlier module loads; type names are compared exactly; a refused module's other exports do not count, so a third module exporting one of them loads; the same modules with disjoint exports all load. | Test |
| FR-069-AC-16 | A manifest whose `semantic.imports` is `{ acme/pkg: "1.0.0" }` with no `import_types` loads exactly as before; one adding `import_types: { acme/pkg: ["T"] }` loads and records the list on its `SemanticModule`; each of a key absent from `imports`, an empty list, a duplicate type name, an empty type name, a non-array value and a non-string entry is refused with `semantic.invalid-value` at `semantic.import_types.<org>/<repo>` (unescaped package key, no index; or `semantic.import_types` for a non-object), in the AC-14 reason form. | Test |
| FR-069-AC-17 | With the provider loaded (a module loaded without refusal, package equal to the import key, at the declared version), an `import_types` entry naming a type absent from the provider's `exports` fails the module with a reason starting `semantic.unknown-import-type` naming the package and the type at `semantic.import_types.<package>`; every listed type exported by the provider loads; with the provider not loaded, loaded at another version, or refused, the entry is unchecked and the warning `semantic.import-unresolved` is emitted where no provider matches. | Test |
| FR-069-AC-18 | A module declaring an import that has neither a `$ref` under that package's schema base in its own data schemas nor a target token in `allowed_links` matching a type listed for that package in `semantic.import_types` loads with the warning `semantic.unused-import` naming the package; a module with either form of use emits no such warning. `*` and role tokens do not count as imported type use, and `allowed_links` use does not create a type-level graph edge. | Test |
| FR-069-AC-19 | A `$ref` under the schema base of a declared import is admitted without being followed or fetched, and a value that would violate the provider's schema validates against the module's own compiled validator (the `$ref` accepts any value); with the provider loaded, one whose type name (file stem without `.json` and `.schema`, `#fragment` ignored) the provider does not export fails `semantic.unknown-import-type` at `<section>[<type>].data_schema.schema`; a `$ref` under the schema base of a package not in `semantic.imports` still fails `semantic.schema-ref-unshipped` naming the `$ref`. | Test |
| FR-069-AC-20 | Two modules whose `$ref`s give a type-level cycle (`<org>/<repo>#<Type>` nodes) fail with `semantic.import-cycle` naming the types that form the cycle; two modules whose packages import each other with no type-level edges fail naming the packages; a cycle where one module has no `$ref`s into it is still refused and named over packages; a package cycle refused although the `$ref` edges form no type-level cycle is named over packages. | Test |
| FR-069-AC-21 | A module with a `semantic` block whose archetype declares `record_validation: { schema: schemas/AnomalyFields.json, locate_absence_at: status }` over a `yield_pattern.match` key `status` loads and records the declaration and its resolved schema on the compiled archetype; `data_schema` validates the composed declaration record, including projected frontmatter fields, while `record_validation` validates the yield record; the same manifest without `record_validation` loads and validates exactly as before. | Test |
| FR-069-AC-22 | Each of `record_validation` in a module without a `semantic` block; on an archetype whose `yield_pattern` has no `match` (absent, or `iterate_over` only); with an unknown sibling key; with `schema` absent or unresolvable; and with `locate_absence_at` absent, empty, non-string or naming a key absent from `yield_pattern.match`, is refused with `semantic.invalid-value` or the AC-4/AC-5 code at its manifest path in the AC-14 reason form, and a valid declaration in the same module is not refused. | Test |
| FR-069-AC-23 | `validate_document_in_registry` over an artifact dispatched by frontmatter `type:` to an opted-in archetype validates FR-011's yield record (`extract::extract` over `yield_pattern.match`, unmodified) against `record_validation.schema` and reports one `semantic.record-invalid` finding per validator error in the validator's order, so two missing required properties give two findings and a conforming document none; the type-only `validate_document` reports none. | Test |
| FR-069-AC-24 | A `required` error (outright or from an `if`/`then` conditional) is located at the document line of the value the `locate_absence_at` locator located; when that locator located nothing the finding is at line 1; no archetype, field or key name appears in the engine. | Test |
| FR-069-AC-25 | A present-but-invalid scalar is located at its value's line; an error in a `multiple: true` array element at the line of the value that became that element, still correct when a `regex` filter, a missing `column` cell or a dropped placeholder removed earlier values; an error in a value with no line of its own at its property's value line; and an error with no property of its own (record root, `additionalProperties`, `unevaluatedProperties`) at the `locate_absence_at` line. | Test |
| FR-069-AC-26 | A document whose `required: true` locator located nothing yields the locator's missing-value finding and no `semantic.record-invalid` finding; a value failing both a locator `assert: choices` and the schema `enum` yields the assert finding only; a conditional absence (locator `required: false`) yields the record finding. | Test |
| FR-069-AC-27 | A fixture module taking the real spec-artifacts-process Anomaly `yield_pattern` (`status`, `resolution`, `safety_impact`, `description`, `assessment` with its `table_row` locator) plus a `closed_by` `frontmatter_field` locator and a `record_validation` schema carrying the closed/resolved/assessed conditionals reports, through `validate_document_in_registry`: for `status: closed` with no `closed_by` and no `resolution`, two findings both at the `status:` line; for `status: assessed` with no assessment section, one finding at the `status:` line; for a valid document, none. | Test |
| FR-069-AC-28 | A fixture module with a different archetype, `state` as `locate_absence_at` and a different schema locates the absence at its own `state` line, and repeated validation yields identical findings in identical order. | Test |
| FR-069-AC-29 | An archetype declaring `record_validation: null` (a key present with no value) is refused with `semantic.invalid-value` at `<section>[<type>].record_validation` in the AC-14 reason form, the message naming that `record_validation` must be a mapping or omitted, whether or not the module has a `semantic` block; the same archetype with the key omitted loads, and a valid declaration is recorded unchanged. | Test |
| FR-069-AC-30 | An archetype declaring `data_schema`, `body_extraction`, `frontmatter_schema_ref`, `grammar_ref`, `defaults`, `allowed_links` or `roles` authored as `null` is refused with `semantic.invalid-value` at `<section>[<type>].<key>` in the AC-14 reason form, naming the archetype, with or without a `semantic` block, in a directory module as in an inline one, and also when it sits in `archetypes:` with no other owned key; a valid sibling archetype in the same module still loads, and the same archetype with the key omitted loads. | Test |
| FR-069-AC-31 | A manifest whose top-level `semantic` is `null` fails to load with `semantic.invalid-value` naming `semantic`, and the same manifest with the key omitted loads with no semantic block. | Test |
| FR-069-AC-32 | For an object archetype with a resolved `data_schema`, registry-backed semantic extraction projects authored domain frontmatter into the existing nested `SemanticExtraction.record`, composing it with FR-081 section-extracted and semantic declaration values; the top-level `semantic-v1` envelope remains unchanged. | Test |
| FR-069-AC-33 | In the nested record, a present frontmatter list value `known_anomalies: []` remains an empty array, an absent `known_anomalies` key remains absent, `supplier: unknown` remains the string `unknown`, and an authored `disposition_clause` is retained unchanged; no field is inferred or defaulted. | Test |
| FR-069-AC-34 | The generic frontmatter projection excludes `id`, `title`, `type`, `object`, `uuid`, `relationships`, `description`, `tags`, and top-level `owner`; every other authored frontmatter key, including undeclared keys, is retained with its JSON type so the resolved `data_schema` validates it and can reject unknown properties under a closed schema. Excluding top-level `owner` from generic projection preserves it as note-level metadata and does not prohibit an explicit `frontmatter_field` locator from projecting a value into the typed record's `owner` property. | Test |
| FR-069-AC-35 | A valid composed declaration record validates against the resolved `data_schema`; a wrong JSON type, invalid `support_status`/`severity` enum, invalid `end_of_support` format/date, or undeclared `digest` under a closed schema makes document validation invalid with a `semantic.record-invalid` diagnostic naming the failing property path, while conforming values pass. | Test |
| FR-069-AC-36 | An invalid frontmatter value is located at the source line of its key; a missing required property is located at the opening frontmatter line; unknown-property findings name the undeclared property and use its source line. | Test |
| FR-069-AC-37 | An archetype without a resolved `data_schema` produces no frontmatter-projection schema findings, and the existing semantic extraction output remains valid against `semantic-v1.schema.json`. | Test |
| FR-069-AC-38 | When semantic declaration, FR-081 section, and frontmatter sources provide the same record key (a FR-081 section under a frontmatter-owned key excepted, FR-081-AC-19), each later source occurrence emits a `semantic.duplicate-record-key` error at its source line naming the key and the earliest and later source kinds; the key is omitted from the composed record, document validation is invalid, and `data_schema` validates the remaining unambiguous values. | Test |
| FR-069-AC-39 | An archetype whose `yield_pattern.match` declares a `frontmatter_field` locator keyed `K` over frontmatter key `P` (without `multiple`), with `K` a list property of a closed `data_schema`, and a document with `P: [a, b]`, validates and its record holds `K` as `["a","b"]` in authored order, with no `P` property in the record. | Test |
| FR-069-AC-40 | For the AC-39 archetype, a member outside the schema enum (`P: [x]`) fails with `semantic.record-invalid` naming `K` and the value `x` at the line of `P`; `P: []` fails `minItems`; `P: [a, a]` fails `uniqueItems`; and the scalar `P: a` fails as not a list. | Test |
| FR-069-AC-41 | For the AC-39 archetype, a document without `P` validates and its record has no `K` key: the absence is asserted, and `K` is not filled with `[]` or any default. Existing archetypes without the locator project exactly as before. | Test |
| FR-069-AC-42 | For the AC-39 archetype with a two-segment `path: [outer, inner]`, a document with `outer: { inner: [a] }` records `K` as `["a"]` located at the line of `inner`, and a document lacking `outer` or `inner` records no `K`. | Test |
| FR-069-AC-43 | For the AC-39 archetype with `multiple: true`, `K` is the array of resolved values (an authored list `[a]` yields `[["a"]]`) and a schema requiring strings refuses it; with `regex: '^v-(.+)$'` over a scalar `P: v-x` the projected `K` is `x`, and a non-matching `P: y` leaves `K` absent. | Test |
| FR-069-AC-44 | For the AC-39 archetype, `P: null` records `K` as `null` (key present) and yields `semantic.record-invalid` at the line of `P` when the schema does not allow `null`; it is not treated as absent. | Test |
| FR-069-AC-45 | For an AC-39 archetype with `P` different from `K`, a document authoring both `P: [a]` and `K: [a]` yields `semantic.duplicate-record-key` at the later line naming `K` and the source kind `frontmatter` twice, the record has no `K`, and document validation is invalid; where `P` equals `K` one authored key yields no such finding. A top-level `owner` excluded by AC-34 is metadata, not a generic record source, and does not cause a duplicate-record-key finding when an explicit locator projects a nested value to typed `owner`. | Test |
| FR-069-AC-46 | The engine source names none of `regulatedCategories`, `health`, `personal` or `financial` as a key, value or special case, and AC-39..AC-45 pass with a fixture using none of them. | Inspection |
| FR-069-AC-47 | For an archetype whose `data_schema` declares a typed `owner` property and whose explicit `frontmatter_field` locator maps the nested path `[ownership, owner]` to `owner`, a document with scalar top-level `owner: team-a` and `ownership: { owner: team-b }` retains `team-a` as note-level metadata, records typed `owner: team-b`, has no duplicate-record-key finding, and validates; when the mapped leaf is an invalid typed value, `semantic.record-invalid` names `owner` and locates the finding at the nested `ownership.owner` leaf line. | Test |
| FR-069-AC-48 | Inline and filesystem loaders reject a present null, incomplete, malformed or unsupported pin including an unknown profile owner, ID or version. Omitting the pin preserves local `audience` and classification rules. | Test |
| FR-069-AC-49 | A selected profile enforces its classification list, reports `audience` with a direction to rename to `classification`, and never rewrites the input. The object's profile wins, then the artifact's, then local string constraints. | Test |
| FR-069-AC-50 | Closed document and declaration schemas accept core metadata while retaining local requirements, enums, nested closure and unknown-root-key errors. Declaration checks see shared values excluded from AC-34 public projection. Yield records and raw schemas are unchanged. | Test |
| FR-069-AC-51 | A declared payload classification retains its local constraints and source. When a distinct metadata and payload source each supply classification, validation reports both lines and leaves the ambiguous value out of the composed declaration. | Test |
| FR-069-AC-52 | For any module record schema with a nested property marked `x-quire-property-field-reference: true`, a present string value equal to a `fields[].name` validates, while a non-string or nonexistent value fails with `semantic.record-invalid` naming that property and value; an absent optional marked property and an unmarked property do not raise this finding. The same behavior holds when the marked schema is reached through a local or module `$ref`, one with a percent-encoded pointer included, or an `allOf` branch, and when two documents use the same `$ref` text for different schemas. Markers in inactive `anyOf` or `oneOf` alternatives do not apply. An alternative with a marked member loads and is checked when another member of it has a declared-import `$ref` or a `$ref` to a pointer outside `$defs`, such as `#/properties/...`. Findings identify the authored array element line when the marked property is an array item. | Test |
| FR-069-AC-53 | A member marked `x-quire-property-field-reference: "list"` validates when it names a row whose multiplicity has no `upper` bound or one greater than 1, in the table form and in the fence form. It fails with one `semantic.record-invalid` at the member's authored line, naming the member and the value and saying that the row is not a list, when the row's `upper` bound is 1 or less. A value that names no row fails with the AC-52 message instead. A member marked `true` accepts the same scalar row. | Test |
| FR-069-AC-54 | A `data_schema` whose `x-quire-property-field-reference` value is neither `true` nor `"list"` (another string, `false`, `null`, a number, an array or an object), on a nested property or in an `anyOf` or `oneOf` alternative, fails its archetype with `semantic.invalid-value` at `<section>[<type>].data_schema`, naming the schema member and the value. The same schema with `true` or `"list"` loads. | Test |
| FR-069-AC-55 | The extension with `true`, `"list"` or an unknown value fails its archetype with `semantic.invalid-value` at `<section>[<type>].data_schema`, naming the position, at the schema root, under each applicator keyword the check does not read, below such a keyword through a `$ref`, and in a schema that a recursive `$ref` applies again. The same positions without the extension load, and so do a property with the name of the extension, the name inside `default`, `const`, `enum` and `examples`, and a marked definition that nothing references. | Test |
| FR-069-AC-56 | For an object type with a `semantic` context, `extract_filament_core` reports a value that names no row, and a `"list"` member that names a scalar row, as an `error` diagnostic `semantic.record-invalid` naming the member and the value, with the member's authored line as its locus. A value that names a suitable row gives no diagnostic. An unknown value of the extension, and the extension at a position the check does not read, refuse the object type with `semantic.invalid-value` and no node. | Test |
| FR-069-AC-57 | When a document of a `data_schema` holds the name of the extension, each of these on a schema that applies to the record fails the archetype with `semantic.invalid-value` at `<section>[<type>].data_schema`, naming the extension, the nearest member and the reference: a `$ref` with a relative URL, to an anchor, to an `$id` inside the document, or with a pointer through a schema that has its own `$id`; `$dynamicRef`, `$recursiveRef` and `$dynamicAnchor`; an `$id` of any schema below the document root, applied or not, also when the root document has a definition of the same name or the `$id` is the URL of a shipped file; a `$schema` of any schema below the document root; a referenced document whose `$id` is another URL; and a `file:` URL that the validator reads, also when only the file it names, or a file behind that one, has the extension. An `$id` or a `$schema` that is the name of a property, or inside `const`, `default`, `enum` or `examples`, is not refused. The result is the same for `true`, `"list"` and an unknown value. The name counts wherever it is a key, also as the name of a property or in a definition that nothing references, and an unmarked member with a `$ref` to an anchor is refused in such a document. The same schemas without the extension load. A `$ref` by the document's own absolute `$id`, a semantic-core `$ref` with another version segment and a declared-import `$ref` load beside a marked member, which is checked. | Test |
| FR-069-AC-58 | A chain of `$ref`s through 128 schema files that nests at most 256 levels compiles, and so does a schema that nests 256 levels when each `$ref` is followed, a group of schemas that name one another being entered in one place: inside one file or over several, by pointer, by anchor or by `$dynamicRef`. One file more, one level more, or a chain of 20,000 of either is refused with `semantic.schema-ref-depth`, which names a file of the chain, in whatever order the files are read, and the process does not end. A `$ref` to the `$id` of a schema inside a file counts like one to a file, and one with an `$id` beside it that its draft ignores counts like any other. A schema in which 1,000 definitions name one another through one list compiles, and a cycle that is 20,000 levels long is refused. A schema without a `semantic` block has the same limit of levels, and reads at most 128 files by `file:` URL, itself included. | Test |
| FR-069-AC-59 | A value is validated against a schema on a stack sized for the levels of the value, so that a recursive schema over a document that nests as deep as it can be read gives its verdict on a thread with a 2 MiB stack, and the process does not end. A value that nests deeper than 160 arrays and objects is reported as not validated and never passes. A wasm build cannot size a stack. There, once a schema that refers back to itself is compiled, a value of at least one array or object is reported as not validated, and never passes, when the levels of the deepest such schema, times one more than the levels of the value, are more than 128, which the 1 MiB stack of a wasm build holds. | Test |
| FR-069-AC-60 | A module whose `semantic.imports` has the key `units` or `Acme/Units` is refused with `semantic.invalid-value` at `semantic.imports`; the keys `acme/units` and `acme/units/length` load. | Test |

## Dependencies

- **Upstream**: [FR-013](./FR-013-archetype-loader.md), [FR-076](./FR-076-relationships-extraction.md) (typed relation keys), [FR-045](./FR-045-filament-core-extraction-engine.md), [FR-067](./FR-067-versioned-assurance-export.md); `agent-ix/quoin` FR-070/FR-073/FR-075; `agent-ix/filament-core-service` FR-035-AC-13..15, `#23`; `agent-ix/filament-core-data` (PLAT-212): `schema/semantic/v1/module-manifest.schema.json` and `module-semantic-block.schema.json` SHALL add optional `import_types` (map of package identity to an array of non-empty unique strings) and ship in a new `@agent-ix/semantic-schema` / `agent-ix-semantic-schema` release, which the loader consumes through its Cargo git dependency
- **Downstream**: [FR-070](./FR-070-typed-properties-extraction.md), [FR-071](./FR-071-clause-and-operation-extraction.md), [FR-072](./FR-072-semantic-extraction-surface.md)
