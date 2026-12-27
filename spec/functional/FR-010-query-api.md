---
id: FR-010
title: "Query API Surface (section, sections, tables, lists, diagrams, search)"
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

The crate SHALL expose the following query functions in module `quire_rs::query`:

```rust
pub fn section<'d>(doc: &'d QuireDocument, heading: &str) -> Option<&'d QuireSection>;
pub fn sections<'d>(doc: &'d QuireDocument, level: Option<u8>) -> Vec<&'d QuireSection>;
pub fn parse_table(content: &str) -> Option<TableResult>;
pub fn parse_tables(content: &str) -> Vec<TableResult>;
pub fn table_from_section<'d>(doc: &'d QuireDocument, heading: &str) -> Option<TableResult>;
pub fn parse_bullet_list(content: &str, pattern: Option<ListPattern>) -> Vec<ListItem>;
pub fn extract_diagrams<'d>(doc: &'d QuireDocument, language: Option<&str>) -> Vec<DiagramBlock>;
pub fn search<'d>(doc: &'d QuireDocument, query: &str) -> Vec<SearchResult<'d>>;
```

Semantics match `agent-ix/quire/src/core/query.ts` exactly:

- `section()` returns the first section by exact heading match (case-sensitive).
- `sections()` flattens the tree; optional `level` filters to that heading level.
- `parse_table()` accepts pipe-delimited markdown table syntax; returns `None` if no table found at the top of `content`.

> **CR-007 (escaped pipes in table cells, 2026-06-12):** table rows split on
> **unescaped** pipes only — GFM's `\|` escape is a literal pipe in the cell
> text, with the backslash consumed (`<service\|alias>` is ONE cell reading
> `<service|alias>`); all other backslashes are kept verbatim. The original
> port used a naive `split('|')`, so an escaped pipe split the cell, shifted
> every later cell left-to-right, and the header-count truncation then
> silently dropped the final column — plausible-looking corrupted rows with
> no diagnostic. Surfaced by the 2026-06-11/12 configuration-table migration
> (helm-charts, sync-github-service had in-cell `\|` enums). This is an
> intentional GFM-conformance extension of the TS reference (recorded in
> `tests/parser_parity/divergences.md` §10); the production Python surface
> consumes this crate via the `quire` wheel, so the fix covers both.
> See FR-010-AC-4.
- `parse_bullet_list()` recognizes `- `, `* `, `+ ` bullets; the optional `pattern` parameter (`BoldDescription`, `BoldColon`, `Plain`) refines how the bullet text is split into `title` and `description`.
- `extract_diagrams()` returns every fenced code block; optional `language` filters by language tag (case-sensitive).

> **CR-008 (fence line and fence rules, PLAT-1682):** each `DiagramBlock` carries
> `line`, the 1-based line of its opening fence. For `extract_diagrams` it is the
> line in the full file, frontmatter counted (and with CRLF line endings or a
> leading byte-order mark, lines are still counted by `\n`); for
> `diagrams_from_content` it is the line within the passed slice. `index` is the
> 0-based ordinal among the returned blocks, so with a `language` filter it counts
> only blocks of that language. Fence recognition is exactly the model of
> [FR-007](./FR-007-fenced-block-heading-walk.md) rules 1 to 6: three or more
> backticks or tildes, indentation measured from the enclosing list item's content
> column, a closing fence of the same character at least as long as the opener, and
> block quotes out of scope. The **info word** is the leading run of word
> characters (`\w*`) of the text after the whole opening run, after optional
> whitespace: `mermaid` for ` ```mermaid ` and for ` ````mermaid `, `c` for
> ` ```c++ `, and the empty string for ` ```{.mermaid} ` or a bare fence. Headings
> inside a block are not headings, and headings after the closing fence set
> `section` again. This extends [FR-011](./FR-011-body-extraction-dsl.md) CR-004,
> whose scanner also backs the `code_block` locator. Consumer: quire-cli FR-042
> names blocks by `line`.

- `search()` returns substring matches across heading and content, with section ID and byte offsets.

### Every table of a section (PLAT-2873)

A reader that takes a section by its heading and wants its tables SHALL use one
rule, the rule of [FR-049](./FR-049-verification-reference-integrity.md) for
declared tables: it reads **every** table of **every** section with that heading,
in document order. A table under a deeper heading belongs to the section above it.
A table in a fenced code block is an example and is not read. `parse_table` and
`table_from_section` stay what their names say, the first table of a text, and no
reader of the engine takes criteria, constraints, terms or records through them.

A reader that cannot use one of these tables SHALL name it with its line when the
table states something that is then in no result.

<a id="row-outside-every-table"></a>

### A row outside every table (PLAT-3233)

A blank line, a line of text or a missing separator line cuts a row off from its
table, and the row is then in no result although the page still shows it. A reader
that takes the rows of a section into a record SHALL report each such row at its
line. A line is a **row outside every table** when no table that the reader takes
holds it and one of these is true:

- it begins with a pipe, or ends with one that is not escaped;
- it splits at its pipes into as many cells, two or more, as the table above it
  in the section, or as the first table when none is above it;
- it holds a pipe and follows a line of the table without a blank line between,
  where a Markdown renderer shows it as a row;
- it holds a pipe and the next line is the separator line of a table.

The marks of a block quote around the line are not part of it, so a quoted row
counts. Indentation is no exception, because an indented table is read as a table.
Line endings, LF or CRLF, make no difference. These lines are none:

- a line of a fenced code block, also of one in a list item or a block quote;
- the text of an HTML comment;
- a heading, a separator line and a line of blank cells;
- an item of a bullet list whose text does not begin with a pipe;
- a line of a whole table in a block quote, one with its separator line, when the
  section has tables and none with those columns: it is quoted material. Columns are
  compared as the readers match them, in any order and without case, spaces, hyphens,
  underscores and the marks of emphasis, code and links.

A pipe in a code span or behind a backslash is text, so a sentence that names a
choice such as `` `a | b` `` is no row, also when the code span runs over several
lines. A line that begins with a pipe is a row whatever code it holds, except one
inside such a longer span that does not end with a pipe too.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-010-AC-1 | Each function signature compiles and is `pub` from `quire_rs::query`. | Test |
| FR-010-AC-2 | For every test fixture in `~/dev/quire/tests/` that exercises these functions, the Rust counterpart returns equivalent results. | Test |
| FR-010-AC-3 | `section()` is `O(n)` where `n` is the total section count; `extract_diagrams()` is `O(lines)`; no quadratic behavior in any function. | Analysis |
| FR-010-AC-4 | (CR-007) `parse_table`/`parse_tables` treat `\|` as a literal pipe in cell content (escape consumed) in header and body cells, including a cell-final `\|` (not eaten by border trim); non-pipe backslashes (`\d`, `C:\tmp`) pass through verbatim; borderless rows split identically. A GFM alignment separator (`\|:---\|:---:\|---:\|`) is recognized, and all three bullet markers (`-`, `*`, `+`) parse — previously untested characterization now pinned. | Test |
| FR-010-AC-5 | (CR-008) `extract_diagrams` returns each block's `line` as the 1-based line of its opening fence in the full file: with and without frontmatter, the same block reports the same line as its position in the file text. `diagrams_from_content` reports the line within the slice. | Test |
| FR-010-AC-6 | (CR-008) A fence closes only on a fence of the same character at least as long as the opener: a shorter backtick run, a tilde run inside a backtick block, and a closing line carrying an info string are content; a longer closing run closes. Lines after the closing fence, including headings, are attributed to the right `section`. | Test |
| FR-010-AC-7 | (CR-008) A fence indented up to three spaces opens a block; one indented four spaces does not. Backtick and tilde fences both open blocks; a backtick opening line whose info string contains a backtick does not. | Test |
| FR-010-AC-8 | (CR-008) The info word is read after the whole opening run: ` ````mermaid ` and ` ~~~~mermaid ` are `mermaid` blocks and a `mermaid` filter selects them; ` ```c++ ` has the language `c` and ` ```{.mermaid} ` the empty language. With a language filter, `index` counts only blocks of that language. | Test |
| FR-010-AC-9 | (CR-008) Fences nested in list items (an ordered `1.  ` item and a nested bullet, whose content columns are 4 and 6) are returned by `extract_diagrams` with the right `line`, `source` and `section`; a fence indented four spaces past the item content is not a fence. | Test |
| FR-010-AC-10 | (CR-008) `line` of a block in a document with CRLF line endings, and in one with a leading byte-order mark, equals the 1-based position of its opening fence line in the file text, with and without frontmatter. | Test |
| FR-010-AC-11 | (CR-008) A fence left open inside a list item ends the block at the first non-blank line indented less than the item's content column (the block keeps the lines before it, and `section` follows later headings); a lazy continuation line keeps the item open. | Test |
| FR-010-AC-12 | (PLAT-2873) The tables of a section are those of every section with the heading, in document order: a second table after a sentence, a table under a deeper heading and a table of a second section with the same heading are given with the line of each row. A table in a fenced code block, and one under the next heading of the same level, are not. | Test |
| FR-010-AC-13 | (PLAT-3233, PLAT-2192) A row is outside every table after a blank line, a line of text, a comment line or a subheading, without a leading pipe, in a block quote, in a quoted whole table whose header has the table's columns in another letter case, order or marking, and in a table without its separator line; each is given with its line, for LF and CRLF alike. A row missing the leading pipe under a bordered table ends that table and is reported with its line; later rows are not silently consumed or lost. A new block, including a list item containing wiki links, ends a table without being reported as a row. A pipe in a fenced code block (also in a list item or block quote), an HTML comment, a code span, an escaped pipe, a heading, a quoted whole table with other columns and a sentence with another number of cells than the table yield none. | Test |

## Dependencies

- **Upstream**: [US-002](../usecase/US-002-developer-parses-spec-doc.md), [StR-003](../stakeholder/StR-003-parse-parity-with-quire.md)
- **Downstream**: none
