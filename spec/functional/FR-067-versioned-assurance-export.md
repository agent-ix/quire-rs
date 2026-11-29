---
id: FR-067
title: "Versioned assurance export contract"
type: FR
verification_method: test
evidence:
  - kind: test_case
    ref: tests/it/assurance_export.rs
  - kind: test_case
    ref: tests/it/output_contract.rs
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-018"
    type: "implements"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-055"
    type: "extends"
    cardinality: "1:1"
---
# FR-067: Versioned assurance export contract

## Description

When a caller supplies a loaded corpus, its registry, and source-symbol extraction,
`quire-rs` SHALL emit one deterministic
`AssuranceExport` that validates against the hand-authored
`schemas/output/assurance-v1.schema.json` contract.

The export is a new offline interchange payload. It does not change the
coverage-v1 or properties-v1 payloads governed by
[FR-055](./FR-055-published-output-contract.md), and it is not a command: a CLI
may serialize the library value without becoming the owner of its shape.

## Inputs

- A loaded [FR-025](./FR-025-spec-corpus-model.md) `Spec` and the `Registry`
  used to interpret it.
- Source-symbol extraction and binding results produced under that registry.
- The corpus root used to load the `Spec`; all exported document paths SHALL
  resolve beneath this root.

## Outputs

- `AssuranceExport`, serialized as JSON.
- `schemas/output/assurance-v1.schema.json`, shipped with the crate.
- A typed contract error that names the first unsupported or missing version
  premise and returns no partial export.

## Behavior

The envelope SHALL carry:

1. `format: "quire-assurance"` and `format_version: 1`.
2. One module premise per loaded module, ordered by name, containing its name,
   declared semantic version, and active archetypes ordered by archetype name.
3. The source-grounded artifact, obligation, symbol, relation, and relation-
   observation projections defined by
   [FR-068](./FR-068-source-grounded-assurance-projection.md).

- `read_assurance_export` SHALL validate JSON against the selected published
  schema before constructing typed records.
- The caller SHALL supply the accepted module-version premises.
- When an export names a tuple outside the accepted set,
  `read_assurance_export` SHALL fail closed.

For this contract, an **active archetype** is the first-wins archetype exposed
by `Registry::archetype`; a shadowed `(module, archetype)` declaration is not a
second active premise. Export construction SHALL fail when the tolerant loader
recorded a missing module name, a missing module version, or an archetype load
failure, because any of those conditions makes the version premise incomplete.

The v1 reader parses the complete JSON document while rejecting duplicate
object member names, selects the checked-in v1 schema from `format` and
`format_version`, validates the complete JSON value, then compares every
exported module/version tuple with the caller's accepted set. It SHALL reject
an unknown module as well as a known module with an unaccepted version. The
reader SHALL return no typed records until all stages succeed. JSON input with
128 or more nested arrays or objects SHALL return
`AssuranceError::InvalidJson` without panicking.

> **CR-157** (`agent-ix/quire-rs#386`, 2026-08-31) closes the full-review
> boundary findings before implementation: it defines active-archetype
> first-wins semantics, makes the corpus root an explicit input, treats
> tolerant-loader premise loss as fatal to export construction, and orders
> schema validation before accepted-premise comparison on import.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-067-CON-1 | Maintainers SHALL hand-author the assurance schema; an implementation-derived schema generator is prohibited from defining the contract. | Architecture | Inspection |
| FR-067-CON-2 | Export construction SHALL perform no Git command, network read, persistence, or cross-corpus resolution. | Architecture | Inspection |
| FR-067-CON-4 | The explicit assurance `format_version` SHALL NOT be added to coverage-v1 or properties-v1. Those payloads retain FR-055's artifact-only versioning contract. | Compatibility | Test |
| FR-067-CON-5 | The assurance schema SHALL reject undeclared properties on fixed-shape objects while allowing arbitrary obligation parameter keys only when each value is a string. | Architecture | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-067-AC-1 | The published assurance-v1 schema is valid JSON Schema draft 2020-12, its `$id` ends in `assurance-v1.schema.json`, and a complete fixture export validates with zero errors. | Test |
| FR-067-AC-2 | Export construction refuses an unnamed module, a module with no declared version, an archetype load failure, or a document path outside the supplied corpus root; no partial payload is returned. | Test |
| FR-067-AC-3 | The envelope lists every loaded module exactly once with its declared version, in deterministic order. | Test |
| FR-067-AC-4 | Import refuses an unknown `format_version` or an unaccepted module version before returning any artifact, relation, or evidence record, naming the rejected premise. | Test |
| FR-067-AC-5 | Two exports over identical inputs are byte-identical. | Test |
| FR-067-AC-6 | Withdrawn. | Withdrawn |
| FR-067-AC-7 | Coverage-v1 and properties-v1 output remain byte-identical to their pre-export baselines and contain no assurance `format` or `format_version` key. | Test |
| FR-067-AC-8 | Export construction refuses, naming the language, when the supplied extraction records an unavailable language ([FR-051](./FR-051-source-symbol-extraction.md)-AC-29); no payload is returned, since a schema-valid export that omits that evidence would read as a complete one (CR-201, PLAT-874). | Test |
| FR-067-AC-9 | `read_assurance_export` returns `AssuranceError::InvalidJson` for duplicate JSON object member names at any nesting depth, including names in nested objects, and returns no typed record. | Test |
| FR-067-AC-10 | JSON input with 128 or more nested arrays or objects returns `AssuranceError::InvalidJson` without panicking. | Test |

> **CR-422 note (PLAT-1795):** `serde_json::Value` keeps the last occurrence
> of a duplicate object member, so schema validation after conversion cannot
> detect duplicate input names. The reader now refuses duplicates at every
> depth and excessive nesting with `AssuranceError::InvalidJson`.

> **CR-423 note (PLAT-1795):** serde_json's recursion limit rejects the
> 128th nested array or object, so AC-10 sets the contract at 128 or more
> nested containers.

## Dependencies

- **Upstream**: [FR-025](./FR-025-spec-corpus-model.md),
  [FR-051](./FR-051-source-symbol-extraction.md),
  [FR-053](./FR-053-obligation-record.md), and
  [FR-055](./FR-055-published-output-contract.md).
- **Downstream**: [FR-068](./FR-068-source-grounded-assurance-projection.md)
  defines the records inside the envelope; [IT-001](../integration/IT-001-quire-quoin-assurance-export.md)
  verifies a consumer against the published artifact.
