---
id: FR-006
title: "Frontmatter Extraction with Malformed-Fallback Semantics"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-002"
    type: "implements"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-003"
    type: "implements"
    cardinality: "1:1"
---

## Description

`extract_frontmatter(markdown: &str) -> FrontmatterResult` SHALL:

0. **Byte-Order Mark (BOM) handling**: if `markdown` begins with the UTF-8 BOM (`\xEF\xBB\xBF`), the BOM is stripped before frontmatter detection. The stripped BOM is NOT included in the returned `body`. This matches what editors silently inject and prevents BOM-prefixed files from falling through to the "no frontmatter" branch.
1. If `markdown` (post-BOM-strip) does not begin with `---\n` (allowing for `\r\n` line endings), return `FrontmatterResult { frontmatter: None, body: markdown.into() }`.
2. If `markdown` begins with `---\n` but no closing `---\n` line exists, return `FrontmatterResult { frontmatter: None, body: markdown.into() }`.
3. If a closing `---\n` exists but the content between the fences is not valid YAML, return `FrontmatterResult { frontmatter: None, body: markdown.into() }` — **the entire input is body**. This matches the TS/Py reference: malformed frontmatter is NOT an error; it is treated as content.
4. If the content is valid YAML, return `FrontmatterResult { frontmatter: Some(parsed), body: text_after_closing_fence }`.
5. **Frontmatter status (CR-011).** The result SHALL additionally carry a typed `status ∈ {Absent, Present, Malformed}` reporting *why* `frontmatter` is `None`, or that it parsed: branches 1–2 yield `Absent` (no block, or an unterminated fence); an invalid-YAML block (branch 3) or a valid-but-non-mapping value (array/scalar/bool/number) yields `Malformed`; an **empty / whitespace / comment-only** block (YAML null) yields `Absent` (it carries no metadata and is indistinguishable from having no frontmatter — e.g. a `---`…`---` pair of thematic breaks — so it is not a parse failure); and branch 4 yields `Present`. This is a parity-preserving extension: the `frontmatter` and `body` outputs are byte-identical across all branches (like the BOM/CRLF extensions), so the TS/Py reference comparison is unaffected. The status exists so a boundary consumer (e.g. the Filament extraction engine, [FR-045](./FR-045-filament-core-extraction-engine.md)) can distinguish an absent block from a malformed one without re-deriving it from the raw markdown.

6. **Repeated keys (PLAT-2901).** YAML requires the keys of a mapping to be different. When one mapping of the block, at any depth, gives a key more than once, the reader SHALL keep the last value, as before, and SHALL list each repetition in `repeated_keys` with the path of the key, the line that gives it first and the line that gives it again. The status stays `Present`: a document must not disappear because of it. Every consumer that reports on the document names the repetition ([FR-032](./FR-032-validate-document.md), [FR-024](./FR-024-parallel-repo-walk.md), [FR-050](./FR-050-declarative-coverage-computation.md), [FR-084](./FR-084-two-way-relation-coverage-report.md)).
   - Two keys are the same key when they give the same text as JSON keys: `1` and `"1"`, `true` and `"true"`, `~` and `null`, a key and an alias of it, a tagged and an untagged key.
   - The merge key `<<` is an ordinary key: nothing is merged, and two are a repetition.
   - The same key in two different mappings is no repetition.
   - A line is the 1-based line of the file, where the opening `---` is line 1.
   - A number key gives the text of its value, as Quoin's reader does: `1.0` and `1` are one key. The map holds each spelling.

7. **Keys that do not fit their tag (PLAT-2901).** A plain key with a core-schema tag its text does not fit, such as `!!int x`, has no key text: Quoin refuses the document (its FR-291-AC-6), and Quire treats the block as `Malformed`, as it does a sequence used as a key.

The parsed frontmatter is a `serde_json::Map<String, Value>` (JSON-compatible value tree), not a typed struct — typed deserialization is the consumer's responsibility.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-006-AC-1 | `extract_frontmatter("# heading")` returns `frontmatter: None, body: "# heading"`. | Test |
| FR-006-AC-2 | [FR-001](./FR-001-render-dispatch.md) returns frontmatter with [FR-001](./FR-001-render-dispatch.md) and body `"body"`. | Test |
| FR-006-AC-3 | `extract_frontmatter("---\nid: : malformed\n---\nbody")` (invalid YAML) returns `frontmatter: None, body: full original input` — not an error. | Test |
| FR-006-AC-4 | [FR-001](./FR-001-render-dispatch.md) returns `frontmatter: None, body: full original input`. | Test |
| FR-006-AC-5 | [FR-001](./FR-001-render-dispatch.md) (BOM-prefixed input) returns the same result as the BOM-free equivalent — frontmatter parsed, body equal to `"body"` (no BOM in body). | Test |
| FR-006-AC-6 | `extract_frontmatter("\u{FEFF}# heading")` (BOM-prefixed, no frontmatter) returns `frontmatter: None, body: "# heading"` (BOM stripped from body). | Test |
| FR-006-AC-7 | The result `status` (CR-011) classifies each branch: absent/unterminated → `Absent`; a valid mapping → `Present`; invalid YAML or a non-null non-mapping value (array/scalar) → `Malformed`; an empty/whitespace/comment-only block (YAML null) → `Absent` (not a parse failure). | Test |
| FR-006-AC-8 | (PLAT-2901) A key given twice at the top level, in a nested mapping, in a mapping in a sequence, in a flow mapping and in an anchored value is listed in `repeated_keys` with its path and both lines, a key given three times twice; the status is `Present` and the value is the last one. A block without a repetition, also one with the same key in different mappings, lists none. A block that the event parser rejects and the reader accepts, such as one with a tab after a colon, lists the same keys and lines; a block whose keys cannot be checked is `Malformed`, never one without a repetition. | Test |
| FR-006-AC-9 | (PLAT-2901) `1` beside `"1"`, `0x1` beside `1`, `true` beside `"true"`, `~` beside `null`, an alias beside the key it stands for, a tagged beside the untagged key, and a second `<<` are each listed; one `<<` is not. | Test |
| FR-006-AC-10 | (PLAT-2901) `1:` beside `1.0:`, and `0.5:` beside `5e-1:`, are each listed as one repeated key; `1:` beside `1.5:` and `"1.0":` beside `1:` are not. | Test |
| FR-006-AC-11 | (PLAT-2901) A block with `!!int x: 1`, `!!bool x: 1`, `!!float x: 1`, `!!null x: 1` or an unknown core tag on a key is `Malformed`; `!!int 1: a`, `!!str x: 1`, a local tag such as `!own x: 1`, and a value with a core tag its text fits (`a: !!int 1`, `a: !!str x`) are not. The key check does not judge values: `a: !!int x` is `Malformed` because the reader refuses it. The rule for keys holds also for a block that the event parser rejects, such as one with a tab after a colon or a U+2028; where its tags cannot be checked, a block with a core-schema tag is `Malformed`. | Test |

## Dependencies

- **Upstream**: [US-002](../usecase/US-002-developer-parses-spec-doc.md), [StR-003](../stakeholder/StR-003-parse-parity-with-quire.md)
- **Downstream**: [FR-005](./FR-005-parse-document-api.md) (`parse_document` populates `QuireDocument.frontmatter` via this)
