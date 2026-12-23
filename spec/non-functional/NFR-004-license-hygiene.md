---
id: NFR-004
title: "License Hygiene Across Transitive Dependencies"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-004"
    type: "traces_to"
    cardinality: "1:1"
---

## Statement

Every direct and transitive dependency of `quire-rs` SHALL satisfy the license policy in `deny.toml` (inherited from `rust-lib-cookiecutter`):

Allowed licenses: MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, CDLA-Permissive-2.0, ISC, Unicode-3.0, Zlib.

`cargo deny check licenses` SHALL exit 0 under `make deny`, which `make ci` runs on the local host. Any new dependency whose license is not in the allowlist requires either:

1. A license exception in `deny.toml` with a comment explaining why this specific dependency is acceptable, or
2. A different dependency choice.

Unknown registries and unknown git sources SHALL be denied; explicit `[sources]` entries are required for any exception.

## Rationale

Org-wide license policy prevents copyleft surprises in a redistributable crate. The `rust-lib-cookiecutter` baseline reflects org-level legal posture; deviations require explicit acknowledgment.

## Acceptance Criteria

> **CR note (2026-12-22, PLAT-2754):** the texts said that the hosted `licenses`
> job runs on every pull request and blocks a dependency. The workflow starts by
> manual dispatch only. The check that runs before a merge is `make deny` in
> `make ci`, on the local host.

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-004-AC-1 | `make deny` (alias for `cargo deny check licenses`) exits 0. | Demonstration |
| NFR-004-AC-2 | With this repository's `deny.toml`, `cargo deny check licenses` exits non-zero and names the crate when a GPL-licensed dependency is added. | Demonstration |
| NFR-004-AC-3 | `deny.toml` source bans (`unknown-registry = "deny"`, `unknown-git = "deny"`) are preserved. | Inspection |

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| Transitive deps satisfying `deny.toml` license allowlist | 100% | 100% | sca-sbom (cargo deny check licenses) |
| `cargo deny check licenses` exit status | 0 | 0 | sca-sbom (cargo-deny) |
| A planted disallowed license fails the check | Pass | Pass | sca-sbom (cargo-deny) |
| Unknown registry / git source bans preserved | Pass | Pass | Inspection (`deny.toml`) |

## Verification

- `make deny`, part of `make ci` on the local host. The `licenses` job of `.github/workflows/ci.yml` runs the same commands on manual dispatch.
