---
id: FR-104
title: "Unread record sections: name a section that holds data no declaration reads"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-081"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-057"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-006"
    type: "traces_to"
---
# FR-104: Unread record sections: name a section that holds data no declaration reads

## Description

Under the `record-sections` mapping, a `##` section goes to the record key its
heading names. A heading that names no key is prose, without a diagnostic
([FR-081](./FR-081-record-sections-extraction.md)). That is right for a note. For
a table it means that the rows are in the document and in no record: a heading
with a typing error, or a section the module never declared, is left out of every
report, and strict validation passes.

Corpus validation SHALL report such a section. FR-081 does not change: the
section stays prose to extraction, and the record has the same content.

## Inputs

- The documents of a corpus and the registry they are validated against.

## Outputs

- One finding per section, of the pack `sections` with the reason
  `unread-section`, located at the heading line.

## Behavior

- The check SHALL apply to a document whose `type` is a loaded type with a record
  schema, in a module whose `semantic.mappings` names `record-sections`. A type
  with a `table_row` locator that names no section reads every table, so its
  documents are not checked.
- A section is **read** when its heading, or that of a section below it, is one of
  these:
  - a key of the record schema, compared as FR-081 compares it, whoever owns the key;
  - `Layout`, where FR-081 reads the layout fence;
  - `Properties`, `Relationships`, `Invariants` or `Operations`;
  - the section that a `body_extraction` locator of the type names;
  - the section that a trace target, a document reference or an obligation source
    of the traceability model names for the type.
- A section **holds data** when it, or a section below it, has a table with at
  least one row, or when its only text is one inline-code value. A bullet list, a
  sentence and a fenced block are not data to this check, because prose has them
  too. The text of an HTML comment is not read.
- Each `##` section that holds data and is not read SHALL give one finding. The
  message SHALL name the heading, the type and whether the section holds a table
  or a value.
- The finding SHALL be a `warning` in both postures when its key is not
  configured, as [FR-057](./FR-057-corpus-check-severity.md) asks of a new check.

## Rationale

The check asks what the module declared and holds no heading of its own, apart
from the four that the semantic mappings fix. A module that wants a table kept as
prose has the severity key, and one that wants it in the record declares a key.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-104-AC-1 | A `ledger` with a `## Closing Balance` table, where the schema has `closing_balances`, and a `## Reviewed On` value, which no key names, gives two warnings with the heading lines and messages that name the heading, what it holds and the type. | Test |
| FR-104-AC-2 | A table under a record key in either spelling, a locator's section, a trace target's section, each of the four mapped headings, or a `##` section with a read section below it, gives no finding. | Test |
| FR-104-AC-3 | A sentence, a bullet list, inline code within a sentence, a fenced block, a table without rows, and a table inside a comment or a fence give no finding. | Test |
| FR-104-AC-4 | A type without a record schema, and a type of a module that does not name `record-sections`, give no finding. | Test |
| FR-104-AC-5 | `sections:unread-section` is a warning in both postures when not configured, and `error` and `off` apply in both. | Test |

## Dependencies

- **Upstream**: [FR-081](./FR-081-record-sections-extraction.md), [FR-057](./FR-057-corpus-check-severity.md)
- **Downstream**: a repository whose documents hold such tables on purpose sets the key to `off`.
