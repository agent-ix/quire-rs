---
id: FR-046
title: "Expose Filament extraction through Python and keep the core WASM-buildable"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-016"
    type: "implements"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-045"
    type: "requires"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-023"
    type: "extends"
---
# [FR-046] Expose Filament extraction through Python and keep the core WASM-buildable

## Description

The `quire-rs` distribution SHALL expose the canonical Filament extraction engine through
the Python `quire` wheel, delegating to the Rust implementation, and the core SHALL still
build for `wasm32`.

## Inputs

- The same JSON-serializable one-document extraction input defined by [FR-045](./FR-045-filament-core-extraction-engine.md)

## Outputs

- The same JSON-serializable `CoreExtractionResult`-compatible output defined by
  [FR-045](./FR-045-filament-core-extraction-engine.md)

## Behavior

- The Python binding SHALL accept native Python dict/list/scalar values and return native
  Python dict/list/scalar values without spawning a subprocess.
- Binding layers SHALL NOT contain independent extraction policy.
- Binding layers SHALL translate inputs and outputs only.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-046-CON-1 | The Python binding SHALL NOT use `subprocess`, sockets, or JSON-over-stdio for this extraction path. | Architecture | Inspection |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-046-AC-1 | The Python binding returns native values, not a JSON string: a Tier 1 document yields one validated node, and unparsable frontmatter yields a `parse_failed` error. | Test |
| FR-046-AC-3 | Static inspection finds no extraction-policy branches in binding code beyond input/output conversion and error mapping. | Inspection |
| FR-046-AC-4 | A default Rust build without the Python feature remains free of Python/CPython linkage, and a WASM target check with filesystem-free features succeeds: `make check-wasm`, run by the CI "Wasm feature check" step. | Static |

## Dependencies

- **Upstream**: [FR-045](./FR-045-filament-core-extraction-engine.md), [FR-023](./FR-023-python-binding-surface.md)
- **Downstream**: `filament-parser-lib` [FR-118](ix://agent-ix/filament-parser-lib/FR-118) and Filament IDE [FR-046](ix://agent-ix/filament-ide/FR-046)
