---
id: FR-011
title: "Body-Extraction DSL Evaluator: Six Locators + Single/Multi-Yield Patterns"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-003"
    type: "implements"
    cardinality: "1:1"
  - target: "ix://agent-ix/filament-parser-lib"
    type: "implements"
    cardinality: "1:1"
---

## Description

`quire-rs` SHALL evaluate the body-extraction DSL used by `spec-objects-*` and `spec-objects-business` manifests. The DSL is YAML, loaded into a strongly-typed `ExtractionDsl` Rust struct by the consumer; the engine consumes the deserialized values.

### Locator primitives (6)

A `Locator` describes how to find one or more values in a parsed `QuireDocument`. The engine SHALL support all six primitives currently defined in `filament-parser-lib`:

| Primitive | Reads | Parameters |
|---|---|---|
| `frontmatter_field` | value at a JSONPath in `doc.frontmatter` | `path: Vec<String>` |
| `section_body` | text content of a section by heading (ISO section-number prefix normalized) | `after_heading: String` |
| `code_block` | source of a fenced code block by language, **resolved from the `under_section` content slice** (section-owned) | `language: String`, `under_section: Option<String>` |
| `table_row` | rows from a markdown table, optionally within a section | `under_section: Option<String>`, `column: Option<String>` |
| `list_item` | items from a bulleted list, optionally within a section, optional list pattern | `under_section: Option<String>`, `pattern: Option<ListPattern>` |
| `heading` | heading text of a section by level or path (ISO section-number prefix normalized) | `level: Option<u8>`, `path: Option<Vec<String>>` |

> **CR-005 (heading number normalization, 2026-06):** the `from: heading` locator
> resolves and projects the **section-number-normalized** heading text (stripping a
> leading `\d+(\.\d+)*\.?` prefix), the same normalization `section_body` /
> `after_heading` already applies ([FR-010](./FR-010-query-api.md)). ISO section numbering (`## 2. Scope`) is
> therefore decorative: a `regex: ^Scope$` heading locator matches both `## Scope`
> and `## 2. Scope`. This makes the master-requirements archetype (spec-artifacts-iso
> [FR-003](./FR-003-archetype-schema-surface.md)) validate the numbered specs that dominate the corpus without forcing a
> renumbering sweep. See FR-011-AC-20.

### Section-owned `code_block` resolution — CR-003

The `code_block` locator is **section-owned**: it resolves fenced blocks from the
content slice of `under_section` (or, when `under_section` is absent, from the joined
section bodies of the document — or, under multi-yield, the iteration unit's local
scope), exactly like `table_row` and `list_item`. This guarantees containment and
determinism: a `code_block per_match` locator isolates per unit under `iterate_over`,
and a `code_block` assert under iteration checks only that unit's content.

> **CR-003 note:** The original implementation resolved `code_block` against a
> **document-wide diagram catalog** (`extract_diagrams(doc)` — every fenced block in
> `doc.raw`, each annotated with its nearest heading) and then filtered by
> `under_section == block.section`. That defeated per-unit scoping under multi-yield
> (`scope_to_section` carries the whole document's `raw`, so the locator saw the entire
> document) — a latent gap surfaced during the markdown-validation review. It was latent
> because the only `code_block` users (`process`, `state_machine`, `event` in
> `spec-objects-business`) are single-yield with a unique `after_heading`. The fix makes
> the locator read the section content slice (`diagrams_from_content(&content, …)`)
> while the document-wide `extract_diagrams` remains a **separate harvest query**
> ([US-010](../usecase/US-010-llm-extracts-for-rag.md) / RAG), no longer the locator substrate. No manifest/schema change: the three
> object types already declare `after_heading`.

### Fence-character parity for `code_block` — CR-004

> **Superseded in part by CR-004a (PLAT-1682):** fence recognition is now the
> CommonMark model of [FR-007](./FR-007-fenced-block-heading-walk.md) rules 1 to 6
> ([FR-010](./FR-010-query-api.md) CR-008): a closing fence must also be at least as
> long as the opener and carry no info string, indentation is measured from the
> enclosing list item, and fences nested in list items are recognised by the
> `code_block` locator ([FR-011-AC-22](#acceptance-criteria)). The matching-character
> rule below stands.

The fenced-code-block scanner that backs `code_block` (and the document-wide
`extract_diagrams` harvest) SHALL recognize **both** ` ``` ` (backtick) and `~~~`
(tilde) fences, capturing the info-string (language word) after either fence, and
SHALL close a block ONLY on a fence line whose character **matches** the opening
fence. A `~~~` line inside a ` ``` ` block (and a ` ``` ` line inside a `~~~` block)
is **content**, not a close. This mirrors the parser's heading-walk fence model
([FR-007-AC-3](./FR-007-fenced-block-heading-walk.md) tilde support, [FR-007-AC-4](./FR-007-fenced-block-heading-walk.md) matching-character independence), so the
heading walk and the code-block scanner agree on what opens and closes a block.

> **CR-004 note:** The original scanner (`src/query.rs`) recognized backtick fences
> only (`^```(\w*)`), matching the TS reference's `extractDiagrams`. The parser's
> heading walk already handled `~~~` ([FR-007-AC-3](./FR-007-fenced-block-heading-walk.md)/AC-4); the scanner did not, so a
> `~~~`-fenced diagram was invisible to `code_block`/`extract_diagrams` even though
> the same block correctly suppressed inner headings during the parse walk. The fix
> extends the scanner to the same two-fence, matching-character model. This is an
> intentional extension of the TS surface (recorded in
> `tests/parser_parity/divergences.md` §9), not a parity break: the TS suite has no
> `~~~` `extractDiagrams` fixture. No manifest/schema change.

### Per-locator `regex:` projection

A `Locator` MAY carry an optional `regex:` string that **projects** the resolved
raw value before it is yielded (extraction) or asserted (validation). The projection
rule:

- The `regex` is compiled and matched against the resolved value.
- If it has **at least one capture group**, the projected value is **capture group 1**.
  With no capture group, the projected value is **group 0** (the whole match).
- A **non-match drops the value**: the key is omitted (single-yield) or the unit
  contributes nothing for that key (multi-yield), exactly as a `required:false` miss.
  When `required:true`, a non-match is a `MissingField`.
- An **invalid `regex`** (fails to compile) yields an **empty** projected value (the
  locator contributes nothing); it is not a load error here (the DSL validator may
  separately flag it).

The `regex` projection is independent of the `assert.id_pattern` facet ([FR-033](./FR-033-locator-assert-facet.md)):
`regex` shapes the *extracted* value; `id_pattern` *checks* it at validate time.

### Whole-value `{{...}}` rule

A resolved value whose trimmed content is unresolved `{{ … }}` template markers
and whitespace alone is treated as a placeholder (empty for extraction purposes;
reason `placeholder` at validate time per [FR-032](./FR-032-validate-document.md)).
A value that holds any other text is content: a `{{…}}` token in it, at its start
or its end included, does NOT trigger this rule.

> **PLAT-2902 note:** only the first and last characters were compared, so a value
> that began with one marker and ended with another was dropped with the text
> between them.

### Substrate when `under_section` is `None`

When a `table_row`, `list_item`, or `code_block` locator omits `under_section`, its
substrate is the **document body** formed by joining all section bodies (in document
order). For `table_row` specifically, resolution is **first-table-then-any**: the
first markdown table found in the joined substrate is used; subsequent tables are
considered only if the first yields nothing for a required column. Without a named
section there is no list of tables that belong together.

### Tables of a named section (PLAT-2873)

A `table_row` locator with `under_section` yields the rows of every table that it
selects among the tables of the section (FR-010-AC-12), in document order:

1. with an `assert.columns`, the tables whose header conforms, so that several
   locators can each read their own tables under one heading;
2. otherwise, with a `column`, the tables that have the column;
3. otherwise, or when no table conforms, every table for a locator without
   `assert.columns` and the first table for one with it.

`iterate_over` with the kind `table_row` gives one unit for each row of every table
of the section, also when the path leads to more than one section. (`code_block`'s
section-owned model under multi-yield is unchanged — see CR-003 above.)

### Yield patterns (single XOR multi)

Each `body_extraction.yield_pattern` is one of:

- **Single-yield (`match`)** — emits exactly one record (or zero if any required locator fails). `match: HashMap<String, Locator>` (insertion-ordered for determinism).
- **Multi-yield (`iterate_over` + `per_match`)** — emits one record per iteration unit:
  - `iterate_over: { section_path: Vec<String>, kind: heading|list_item|table_row, depth: Option<u8> }`
  - `per_match: HashMap<String, Locator>` evaluated against each iteration unit's local scope

With the kind `heading` each record also holds `heading`, the unit's heading text,
and `content`, the unit's authored text as a `section_body` reads it (below), its
subsections included.

### Where a `section_body` ends (PLAT-2902)

The value of a `section_body` locator is the authored text of its section: every
byte from the line after the heading to the next heading of the same or a higher
level, or to the end of the document, trimmed. A deeper heading and its content
are part of the value, as written. For a section with no deeper heading the value
is its `content` ([FR-008](./FR-008-byte-exact-slicing.md)). A locator that names
a deeper section reads that section and what is under it, so an archetype that
declares a section and one of its subsections holds the subsection's text under
both keys.

> **PLAT-2902 note:** the value ended at the first deeper heading, so an authored
> `###` subsection was absent from the extraction record, with no diagnostic.

### Required vs optional locators

Each locator has an implicit or explicit `required: bool`. When `required: true` and the locator fails to find a value, the evaluator returns `QuireError::MissingField { key, locator }`. When `required: false`, the key is omitted (single-yield) or the iteration unit is skipped (multi-yield, only if the iteration locator itself fails).

### Multi-value collapse — `multiple: true` (CR-006)

By default a locator bound under a `match:`/`per_match:` key **collapses to the
first** resolved value (first-wins). A locator MAY declare `multiple: true`, in
which case the yielded record keeps **every** resolved value, in document order,
as a **JSON array**. This lets authors split an inherently complex flow into
several smaller diagrams (e.g. multiple mermaid blocks under `## Workflow`)
instead of being forced into one oversized diagram because the evaluator keeps
only the first block.

- `multiple` defaults to `false`; absent-flag behavior is byte-identical to the
  prior first-wins contract.
- In a **fallback chain**, the flag is read from the primitive that actually
  produced the values (the chain hit), not the canonical head.
- Under multi-yield, the array is per iteration unit (each unit keeps its own
  full value list).
- `required` semantics are unchanged: zero resolved values is still a miss.

> **CR-006 note (2026-06-11):** the first-wins collapse silently dropped every
> located value after the first — a `process` object with a sequence diagram AND
> a state diagram under `## Workflow` surfaced only one, with no diagnostic.
> Discovered during the spec-objects format walkthrough (decision #13:
> typed diagram anchors + DSL multi-value support).

> **CR-007 note (2026-11-26):** FR-011-AC-1 no longer requires parity with the
> `filament-parser-lib` Python reference. Its `filament_parser/dispatch.py`
> delegates Tier 2 extraction to `registry.extract_tier2`; the reference has no
> independent Locator evaluator. Comparing its output with Quire would compare
> the engine with itself. AC-1 therefore checks direct expected outputs for each
> primitive against one small fixture.

> **CR-008 note (2026-11-29):** AC-5 is retired. It compared extraction output
> with records recorded from a retired Python implementation, over manifests
> copied from other repositories. The locator primitives and yield patterns are
> covered by this requirement's other criteria, and fallback chains by
> [FR-016](./FR-016-secondary-locators.md).

### DSL structural validation (load-time)

When a manifest entry's `body_extraction` is loaded, the loader SHALL validate the DSL's structural integrity before storing it:

- `yield_pattern.match` and `yield_pattern.iterate_over` are **mutually exclusive (XOR)**. A DSL setting both is `QuireError::ArchetypeLoadError { reason: "match and iterate_over are mutually exclusive" }`. A DSL setting neither is also a load error.
- **Unknown keys** under `body_extraction`, `yield_pattern`, or any `Locator` produce `QuireError::ArchetypeLoadError { reason: "unknown DSL key <k>" }`. The loader is strict to surface typos at author time.
- A `Locator` with no `from:` field, or a `from:` value not in {`frontmatter_field`, `section_body`, `code_block`, `table_row`, `list_item`, `heading`}: load error.

### Evaluation edge cases

- **Iterate root not found**: `iterate_over.section_path` referencing a section that does not exist in the document → returns zero records and emits `Diagnostic::IterateRootMissing { path }`.
- **Iteration unit yields no per_match values**: emit zero records for that unit, no diagnostic (this is the normal "no match" case for `per_match` evaluation).
- **Empty body**: a document with frontmatter but `sections: []` against a `section_body` locator returns `MissingField` if `required`, `None` otherwise.

### Purity

`extract` SHALL be pure (no I/O, deterministic). Given identical inputs it produces identical `ExtractionResult` across runs and threads.

### Bounded output

Per-call output is bounded by document size: `records.len() <= max(headings, list_items, table_rows)` for multi-yield; `records.len() <= 1` for single-yield. The engine does NOT impose an additional cap. Pathological documents (millions of iteration units) consume memory proportional to output size; consumers SHOULD bound input via [NFR-002](../non-functional/NFR-002-parse-latency.md)'s 5 MB envelope.

### Public API

```rust
pub fn extract(doc: &QuireDocument, dsl: &ExtractionDsl)
    -> Result<ExtractionResult, QuireError>;

pub struct ExtractionResult {
    pub records: Vec<serde_json::Map<String, Value>>,
    pub edges: Vec<ExtractedEdge>,
    pub diagnostics: Vec<Diagnostic>,
}
```

### Record-derived edges (`emit_edges`)

A `body_extraction` MAY declare an `emit_edges:` list of `{ type, target }`, where
`target` is a literal string or a Locator. Each spec projects an edge
`{ record_index, type, target }` for each extracted record (single- or
multi-yield). A frontmatter list named by a `frontmatter_field` target gives one edge
per string element. A target whose Locator reads only `frontmatter_field` also names a
reference field of corpus resolution ([FR-026](./FR-026-intra-spec-reference-resolution.md)-AC-15). These record-derived edges are distinct from the per-document
frontmatter/`ix://` harvest (`harvest_edges`, [FR-028-AC-6](./FR-028-expanded-python-binding-surface.md)): `emit_edges` traces
*extracted record fields* to targets, while `harvest_edges` traces *frontmatter
`relationships` + body links*. Both surface through the Python `extract()` envelope's
`edges` key ([FR-028-AC-4](./FR-028-expanded-python-binding-surface.md)/AC-9).

Single-yield DSLs return `records.len() <= 1`; multi-yield returns one record per iteration unit.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-011-AC-1 | Each of the 6 Locator primitives is exercised by at least one unit test against the shared small fixture document: `frontmatter_field` resolves `FR-001`, `section_body` resolves `the purpose`, `code_block` finds a Mermaid body containing `A-->B`, `table_row` resolves two rows with the first beginning `GET` then `/a`, `list_item` resolves two items with the first `**Auth** — token-based`, and `heading` resolves `Purpose` and `API`. | Test |
| FR-011-AC-2 | A multi-yield DSL with `iterate_over: { section_path: [Algorithms], kind: heading, depth: 1 }` against a document with 3 sub-headings under "Algorithms" emits exactly 3 records. | Test |
| FR-011-AC-4 | A DSL with `required: true` against a missing value returns `QuireError::MissingField` naming the DSL key. | Test |
| FR-011-AC-5 | RETIRED: A parity sweep over other repositories' module manifests against a Python reference implementation. | Withdrawn |
| FR-011-AC-6 | A DSL with both `match` and `iterate_over` set under `yield_pattern` produces `QuireError::ArchetypeLoadError` at load time, NOT at evaluation time. | Test |
| FR-011-AC-7 | A DSL with an unknown key (e.g. `from: section_bodyy` typo) produces `QuireError::ArchetypeLoadError` at load time. | Test |
| FR-011-AC-8 | A DSL with `iterate_over.section_path: [Nonexistent]` against a document missing that section returns `ExtractionResult { records: [], diagnostics: [IterateRootMissing] }`. | Test |
| FR-011-AC-13 | A `code_block` `per_match` locator under `iterate_over` is section-owned: against a document where each iteration unit owns its own fenced block, each yielded record receives its own unit's block (not unit #1's for all), and a `required: true` `code_block` locator returns `QuireError::MissingField` for the specific unit that lacks a block — proving containment, not a document-wide fallback. A single-yield `code_block under: X` returns only `X`'s block, excluding a same-language block in a different section. | Test |
| FR-011-AC-14 | The fenced-code-block scanner recognizes both backtick and tilde fences and closes a block only on a matching-character fence line (parity with the [FR-007](./FR-007-fenced-block-heading-walk.md) parser fence model): a `~~~mermaid` block is extracted with language `mermaid`; a tilde line inside a backtick block (and vice versa) is content, not a close; an unclosed `~~~` block is flushed as the final block; and a section-owned `code_block` locator resolves a `~~~` block under its heading. | Test |
| FR-011-AC-15 | A locator with `regex: '(\d+)'` projects capture group 1 from its resolved value; with `regex: '\d+'` (no group) it projects group 0 (the whole match); a value that does not match drops the key (`required:false`) or returns `MissingField` (`required:true`); and an invalid (uncompilable) `regex` yields an empty projected value (the locator contributes nothing, no panic). | Test |
| FR-011-AC-16 | A `table_row` locator with `under_section: None` resolves against the joined section bodies of the whole document and uses the first table found (first-then-any for a required column); a `list_item`/`code_block` locator with `under_section: None` likewise reads the joined-body substrate. | Test |
| FR-011-AC-17 | A required locator whose trimmed resolved value is a whole-value `{{ id }}` marker contributes no extracted value (placeholder); the same `{{x}}` token embedded mid-prose does not trigger the whole-value rule and the surrounding content is extracted normally, also when one marker starts the value and another ends it. | Test |
| FR-011-AC-18 | An unclosed fenced block — both backtick and tilde variants — is flushed as the final block (its trailing content is part of the block, not a phantom following block), parity with the parser's [FR-007](./FR-007-fenced-block-heading-walk.md) unclosed-fence behavior. | Test |
| FR-011-AC-19 | A `body_extraction` declaring `emit_edges: [{type: <t>, target: <string or Locator>}]` projects one `{record_index, type, target}` edge per extracted record and resolved target, in `ExtractionResult.edges` (single- and multi-yield); records lacking the target emit no edge. A `frontmatter_field` target holding a list gives one edge per non-empty string element, in order; an element that is not a string or is a whole-value `{{ … }}` marker gives none. These record-derived edges are distinct from `harvest_edges` (frontmatter/`ix://`) and both flow through the Python `extract()` envelope's `edges` key. | Test |
| FR-011-AC-20 | (CR-005) A `from: heading` locator resolves and projects the section-number-normalized heading text: against a document with `## 2. Scope`, a `regex: ^Scope$` heading locator matches (and a level-only heading locator projects `Scope`, not `2. Scope`) — the same `\d+(\.\d+)*\.?` normalization `section_body`/`after_heading` applies. A bare `## Scope` matches identically. | Test |
| FR-011-AC-21 | (CR-006) A locator with `multiple: true` yields every resolved value as a JSON array, in document order — a `code_block(mermaid under Workflow)` locator against a section holding two mermaid blocks yields both. Without the flag the same locator yields only the first (unchanged first-wins contract). In a fallback chain the flag is read from the hit primitive; under multi-yield each iteration unit keeps its own full list. | Test |
| FR-011-AC-22 | (CR-004a) A `code_block` locator resolves a fence nested in an ordered list item and in a nested bullet, measured from the item content column, and its `at` line is the opening fence line. | Test |
| FR-011-AC-23 | (PLAT-2873) A `table_row` locator with `under_section` yields the rows of every selected table, in document order and each with the line of its row, from a second table, a table under a deeper heading and a second section with the same heading; two locators with different `assert.columns` under one heading each yield the rows of their own tables; `iterate_over` with the kind `table_row` yields a unit for each of these rows. | Test |
| FR-011-AC-24 | (PLAT-2902) A `section_body` value holds the deeper headings of its section and their content as authored, CRLF line endings kept, and ends at the next heading of the same or a higher level: for `## Assessment` with text, a `### Triage` with a `#### Notes` under it, and a following `## Scope`, the value of `Assessment` runs from its first line through the last line of `Notes` and holds nothing of `Scope`; a locator naming `Triage` yields its text and `Notes`; and a `###` unit of `iterate_over` holds in `content`, and reads in `per_match`, its own subsections and not those of the next unit. | Test |

## Dependencies

- **Upstream**: [US-003](../usecase/US-003-extractor-evaluates-dsl.md), filament-parser-lib
- **Downstream**: [FR-016](./FR-016-secondary-locators.md) (fallback locators extend this evaluator)
