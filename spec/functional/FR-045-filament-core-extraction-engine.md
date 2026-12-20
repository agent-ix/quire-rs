---
id: FR-045
title: "Canonical Filament core extraction engine"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-069"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-037"
    type: "requires"
  - target: "ix://agent-ix/filament-core-data/spec/functional/FR-150"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-016"
    type: "implements"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-011"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-026"
    type: "requires"
---
# [FR-045] Canonical Filament core extraction engine

## Description

The `quire-rs` library SHALL provide a Filament-facing extraction API that accepts one
markdown document plus caller-provided ObjectType snapshots and returns a JSON-serializable
core extraction result compatible with the shared `CoreExtractionResult` contract.

## Inputs

- Project id, document id, optional artifact id, relative path, repository name, and markdown text
- A caller-provided ObjectType snapshot containing name, schema, allowed links,
  optional `body_extraction` and `roles`, and plugin flag fields
- Optional request-level `edgeTypes` (verb → `category`, optional `inverse` and
  `composite`) for semantic relationship extraction under [FR-076](./FR-076-relationships-extraction.md)

## Outputs

- Object type records
- Graph node records
- Graph edge records
- Extraction diagnostics
- Extraction errors

## Behavior

- The engine SHALL parse frontmatter and markdown using the existing Rust parser.
- When a document has no usable frontmatter block (absent, an unterminated opening fence,
  or an empty / whitespace / comment-only block), the engine SHALL return an empty
  extraction result with a `no_frontmatter` informational diagnostic and no extraction error.
- When a document has a complete frontmatter fence block that does not parse into a YAML
  mapping (invalid YAML, or a non-empty non-mapping value such as an array or scalar), the
  engine SHALL return an empty extraction result with a `parse_failed` extraction error and
  a `frontmatter_unparsable` error-severity diagnostic, so the failure reaches Filament's
  per-document error index.
- When `frontmatter.object` names an unknown ObjectType, the engine SHALL return no node
  for that object.
- When `frontmatter.object` names an unknown ObjectType, the engine SHALL emit an
  `unknown_object_type` diagnostic.
- When the engine receives an ObjectType with `body_extraction` absent and `has_plugin`
  false, the engine SHALL run Tier 1 frontmatter extraction.
- When an ObjectType has `body_extraction` and `has_plugin` is false, the engine SHALL
  evaluate the existing Rust body-extraction DSL and validate each emitted record.
- When an ObjectType has `has_plugin` true, the engine SHALL surface an extraction error
  or diagnostic and SHALL NOT execute Python plugin discovery.
- The engine SHALL harvest frontmatter relationship sugar and body `ix://` markdown links
  into graph edges with stable provenance metadata.
- The engine SHALL deduplicate duplicate graph edges by source, edge type, and target,
  preserving the first edge and emitting a diagnostic for duplicates.
- The engine SHALL produce stable ids (the JSON array of the identity parts, hashed by nothing) for object type, node, and edge records.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-045-CON-1 | The extraction engine SHALL NOT read PGlite, Electron IPC, HTTP, auth, CloudManager sync, workspace watch queues, or embeddings. | Architecture | Inspection |
| FR-045-CON-2 | ObjectType snapshots SHALL be supplied by the caller. | Architecture | Test |
| FR-045-CON-3 | The engine SHALL NOT discover a runtime registry over the network or from service configuration. | Architecture | Test |
| FR-045-CON-4 | Non-`ix://` graph references SHALL normalize to `ix://<org>/<repo_name>/<value>` before record id generation, where `org` and `repo_name` are caller-supplied via `FilamentExtractionInput` — the engine carries no default org, and a missing `org` is an input (deserialization) error. | Compatibility | Test |

> **CR-012 note:** CON-4 originally hardcoded the org segment
> (`ix://agent-ix/<repo_name>/<value>`). PR #15 parameterized it: `org` is a
> required `FilamentExtractionInput` field and `normalize_ref(org, repo_name,
> value)` emits `ix://{org}/{repo_name}/{value}` (see
> `org_qualifies_refs_from_input_not_a_literal` in `src/filament.rs`). The
> constraint text was aligned with the shipped behavior on 2026-08-04
> (SR-002 FND-002).

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-045-AC-1 | A Tier 1 fixture emits one validated graph node whose `dataJson` includes frontmatter `id` as `code` and frontmatter `title` as `title`. | Test |
| FR-045-AC-2 | A Tier 2 fixture emits graph nodes and record-derived graph edges equivalent to the existing Rust DSL extraction result for the same ObjectType snapshot. | Test |
| FR-045-AC-3 | Unknown ObjectType, no-frontmatter, malformed `ix://`, duplicate-edge, and plugin-flag fixtures produce diagnostics or errors without panicking. | Test |
| FR-045-AC-4 | Frontmatter relationship sugar and body `ix://` links produce deterministic graph edges with source/original-target or original-uri metadata. | Test |
| FR-045-AC-5 | Repeating extraction with identical input produces byte-identical JSON output ordering and stable record ids. | Test |
| FR-045-AC-6 | A document with a complete but unparsable frontmatter fence block yields a non-empty `errors` entry (`parse_failed`) and a `frontmatter_unparsable` diagnostic, while a document with no frontmatter block stays clean (`no_frontmatter` diagnostic, empty `errors`). | Test |
| FR-045-AC-7 | CR-430 (PLAT-2229). Filament extraction reports FR-037 shape failures in `errors`, including with no matching object. Filament also requires an explicit nonempty relationship verb. Snapshots may carry the FR-069 `core_record` pin. The object profile wins over the artifact profile, ambiguous classification sources report both lines and semantic declarations use the same private validation view as document validation. In Tier 1, only root metadata receives the allowance. Explicit `data` keys retain the payload schema constraints. | Test |
| FR-045-AC-8 | A Filament input decodes `edgeTypes` as an optional map of registered verbs and per-type `roles` as a default-empty list. Malformed entries are rejected. Omitted or null `edgeTypes` retains the prior request behavior. | Test |

> **CR-PLAT-1400:** Filament inputs now carry the optional, request-scoped vocabulary consumed by FR-076.

> **CR-011 note:** The original behavior ("frontmatter absent **or unparsable** → empty
> result with a `no_frontmatter` informational diagnostic") conflated two distinct cases
> and was corrected per issue #127: a *malformed* frontmatter block was silently treated
> as a clean extraction, so per-document parse failures never reached Filament's
> `index_errors` (the `MarkStale → apply_stale` path only records a document with a
> non-empty `errors` list). The engine now distinguishes **absent** (clean skip) from
> **present-but-unparsable** (extraction error). The absent-vs-malformed classification is
> owned by the parser — [FR-006](./FR-006-frontmatter-with-fallback.md) now exposes a typed
> frontmatter `status` — and this engine reads that status rather than re-deriving it, so
> there is a single source of truth. Parser FR-006 parity (frontmatter/body outputs) is
> unchanged; the malformed → error decision is Filament-boundary policy.

## Dependencies

- **Upstream**: [FR-011](./FR-011-body-extraction-dsl.md), [FR-026](./FR-026-intra-spec-reference-resolution.md), [FR-028](./FR-028-expanded-python-binding-surface.md)
- **Downstream**: [FR-046](./FR-046-filament-extraction-bindings.md), `filament-parser-lib` compatibility shim, and Filament IDE worker sync
