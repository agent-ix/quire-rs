---
id: FR-028
title: "Expanded Python Binding Surface (Render / Validate / Extract / Edges)"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-023"
    type: "extends"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-001"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-002"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-011"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-026"
    type: "requires"
    cardinality: "1:1"
---

> **CR note (render removal — 2026-06-04):** The render/templating feature is
> **removed** from `quire-rs` (no backward-compatibility layer). This FR drops the
> `render(...)` module-level function and the `QuireRenderError` exception class. The
> retained expanded surface is `validate` / `validate_manifest` / `extract` /
> `extract_frontmatter` / `harvest_edges` / `ExtractionContext` (plus
> `validate_document` from [FR-023](./FR-023-python-binding-surface.md)). FR-028-AC-1 (render byte-parity) is **retired**
> and FR-028-AC-7 is revised to the render-free exception hierarchy. See `spec.md`
> §2bis.

## Description

The `quire` Python module ([FR-023](./FR-023-python-binding-surface.md)) SHALL additionally expose the following surfaces to allow downstream Python services (filament-core, spec-editor, RAG harnesses) to swap their own per-document parse / validate / extract code for the Rust engine. Runtime extraction has two distinct inputs:

- Local authoring/rendering tools may load archetype modules from a filesystem root that was prepared by a CLI or by hand.
- Service/parser runtimes pass ObjectType rows directly from their caller. They SHALL NOT read `.ix`, package manifests, or a local module registry to discover ObjectTypes.

### Module-level functions

- `validate(archetype_name: str, module_root: str, data: dict) -> None` — load the module at `module_root`, resolve `archetype_name`; validates `data` against the archetype's compiled JSON Schema. Raises `QuireValidationError` on the first violation (carrying the dotted field path per [NFR-005](../non-functional/NFR-005-actionable-schema-errors.md)).
- `validate_manifest(payload: dict, schema_path: str) -> list[dict]` — compile the JSON Schema at `schema_path` (using the same `jsonschema` validator the engine uses internally) and validate `payload` against it. Returns `[]` when valid; returns structured violations of shape `{path, message, schema_keyword}` when invalid. Raises `QuireSchemaError` on schema load / compile failure. Consumers SHALL NOT parse exception strings to recover validation detail.
- `extract(archetype_name: str, module_root: str, document_text: str) -> dict` — parse `document_text`, evaluate the archetype's `body_extraction` DSL, and return `{"extraction": [...records], "edges": [{"target", "edge_type"}, ...]}`. Raises `QuireParseError` if the archetype has no DSL.
- `extract_frontmatter(text: str) -> dict` — returns `{"frontmatter": dict | None, "body": str}` from the Rust [FR-006](./FR-006-frontmatter-with-fallback.md) parser. Python consumers SHALL use this body directly; they SHALL NOT re-split YAML frontmatter locally.
- `harvest_edges(doc: dict | str) -> list[dict]` — accepts either a raw markdown string or a parsed-document dict (from `parse_document`); returns deduplicated `[{"target", "edge_type"}, ...]` derived from frontmatter `relationships` and body `ix://` links ([FR-026](./FR-026-intra-spec-reference-resolution.md) per-doc harvest, no resolution).

### ExtractionContext

For service/parser runtimes, the module SHALL expose `ExtractionContext`:

- `ExtractionContext.from_object_types(object_types: list[dict] | {"items": list[dict]}) -> ExtractionContext` — compile caller-supplied ObjectType rows into the same Rust DSL/schema structures used by the native extractor. No filesystem, network, or module-package reads occur.
- `ctx.object_type_names() -> list[str]` — return compiled ObjectType names.
- `ctx.validate(object_type_name: str, data: dict) -> None` — validate extracted data against that ObjectType's schema, raising `QuireValidationError` with structured violation semantics.
- `ctx.extract(object_type_name: str, document_text: str) -> dict` — parse `document_text`, evaluate that ObjectType's `body_extraction`, validate each record, and return `{"extraction": [...records], "edges": [{"record_index", "type", "target"}, ...], "diagnostics": [...]}`.

`ExtractionContext` is the required path for `filament-parser-lib`, `filament-analysis-worker`, and `cloudmanager-local-sync` once they have fetched ObjectTypes from `filament-core-service`. Adding a Python-side parser, splitter, local registry fallback, or exception-string parser to those consumers is non-compliant.

### Grammar functions and `module_root`

`check_grammar(grammar_ref, archetype, document_text, module_root=None)` and `classify_properties(...)` with the same arguments take an optional `module_root`: one module directory or a search root of module directories. If `module_root` is given and no module loads from it, the function SHALL raise `QuireSchemaError` naming the path. It SHALL NOT continue with the default vocabularies.

### Exception hierarchy

The module SHALL expose:

- `QuireBaseError(Exception)` — base class.
- `QuireValidationError(QuireBaseError)` — `SchemaViolation`, `MissingField`, `AmbiguousTarget`.
- `QuireSchemaError(QuireBaseError)` — `UnknownArchetype`, `ArchetypeCollision`, `ModuleCollision`, `ArchetypeLoadError`, `ManifestError`, `InvalidSearchPath`, schema read / compile failures.
- `QuireParseError(QuireBaseError)` — `DslValidationError` and "no body_extraction DSL" sentinel.

### GIL

All new module-level functions SHALL release the GIL for the duration of the Rust computation (parity with `load_repo` and `Spec.from_path` per [NFR-016](../non-functional/NFR-016-binding-overhead.md)).

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-028-AC-1 | (RETIRED — render removal 2026-06-04) Formerly asserted `quire.render(...)` byte-parity with `quire_rs::render_by_name`. The render binding is removed; this criterion is dropped from the required-coverage tally (id retained, immutable). | Inspection |
| FR-028-AC-2 | `quire.validate(archetype, module_root, valid_data)` returns without raising; `quire.validate(archetype, module_root, invalid_data)` raises `QuireValidationError` whose message carries the same dotted field path the Rust validator produces ([NFR-005](../non-functional/NFR-005-actionable-schema-errors.md)). | Test |
| FR-028-AC-3 | `quire.validate_manifest(payload, schema_path)` returns `[]` for valid payloads, returns one or more structured `{path, message, schema_keyword}` records for schema violations, and raises `QuireSchemaError` when `schema_path` is missing / unreadable / fails to compile. | Test |
| FR-028-AC-4 | `quire.extract(archetype, module_root, text)` returns a dict with `extraction` (DSL records) and `edges` (frontmatter + body `ix://` harvest) keys; the `extraction` records match `quire_rs::extract().records` for the same inputs. | Test |
| FR-028-AC-5 | `quire.extract_frontmatter(text)` returns the exact `frontmatter` and `body` produced by Rust `extract_frontmatter`; BOM, CRLF, malformed-YAML, non-object YAML, and missing-fence behavior match [FR-006](./FR-006-frontmatter-with-fallback.md) without any Python-side splitter. | Test |
| FR-028-AC-6 | `quire.harvest_edges(text_or_dict)` accepts both raw markdown and a parsed-document dict; output is deduplicated and equal between the two input shapes for the same document. | Test |
| FR-028-AC-7 | Each `Quire*Error` subclass is `issubclass(QuireBaseError, Exception)` and is importable as `from quire import QuireBaseError, QuireValidationError, QuireSchemaError, QuireParseError`. `QuireRenderError` is not exported (render removed). | Test |
| FR-028-AC-8 | For each new module-level function, a test starts a Rust operation on one Python thread and confirms an observing Python thread runs during a one-millisecond observation window before the operation returns, demonstrating that the binding released the GIL. This criterion checks GIL release; throughput is measured by applicable performance requirements. | Test |
| FR-028-AC-9 | `ExtractionContext.from_object_types([...]).extract(name, text)` returns the same records and emitted edges as the Rust extractor for equivalent compiled ObjectTypes, without reading a module root or `.ix` registry. | Test |
| FR-028-AC-10 | `ExtractionContext` accepts both a bare list of ObjectType dicts and the core API envelope `{items: [...]}`. | Test |
| FR-028-AC-11 | `quire.check_grammar` and `quire.classify_properties` raise `QuireSchemaError` naming the path when `module_root` is absent from disk, is a file, is a directory with no module, is a module whose manifest does not load, or is an unexpanded `~` module directory; both accept a module directory and a search root that holds one. | Test |
| FR-028-AC-12 | `Spec.unread_documents(registry=None, root=None)` returns the unread documents of [FR-024](./FR-024-parallel-repo-walk.md) as dicts with the keys `path`, `reason` and `message`, and an empty list when every document was read. | Test |

## Dependencies

- **Upstream**: [FR-023](./FR-023-python-binding-surface.md), [FR-001](./FR-001-render-dispatch.md), [FR-002](./FR-002-schema-validation-pipeline.md), [FR-011](./FR-011-body-extraction-dsl.md), [FR-026](./FR-026-intra-spec-reference-resolution.md)
- **Downstream**: none
