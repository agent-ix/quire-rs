---
id: NFR-014
title: "RustSec Advisory Checking (cargo-audit)"
type: NFR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/non-functional/NFR-004"
    type: "traces_to"
    cardinality: "1:1"
---

## Statement

`quire-rs` SHALL provide a check of `Cargo.lock` against the RustSec Advisory Database with `cargo-audit`, on the local host and as a hosted job, that fails when a dependency has a known vulnerability.

`cargo-audit` fetches the advisory database on each run. `make deny` ([NFR-004](./NFR-004-license-hygiene.md)) checks licenses and bans and reads no advisory.

### Operational policy

- `make cargo-audit` runs the check on the local host. `make hardening` includes it; `make ci` does not.
- The `audit:` job of `.github/workflows/ci.yml` runs the same command. The workflow starts by manual dispatch only, so no pull request, push or schedule runs the check and it blocks no merge.
- Ignoring an advisory for this check requires an `[advisories]` `ignore` entry in `.cargo/audit.toml` with a one-line rationale. `cargo-audit` does not read the `[advisories]` table of `deny.toml`; that table applies to `cargo deny check advisories`, which no target or job runs.

## Rationale

Supply-chain attacks on Rust crates have happened (e.g. `bincode` advisories, `serde_cbor` deprecation). A person who changes a dependency or prepares a release needs one command that says whether a known one is in the graph.

## Acceptance Criteria

> **CR note (2026-12-22, PLAT-2754):** the texts said that the check runs on
> every pull request and daily, and blocks a merge. The workflow starts by
> manual dispatch only. AC-1, AC-3 and the table now name the command and what
> it does when it runs.

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-014-AC-1 | `make cargo-audit` and the `audit:` job of `.github/workflows/ci.yml` run `cargo audit` on the locked dependency graph. | Inspection |
| NFR-014-AC-2 | An advisory ignored in `.cargo/audit.toml` has a one-line rationale comment; with no such file, none is ignored. | Inspection |
| NFR-014-AC-3 | `cargo audit` exits non-zero and names the advisory for a lockfile that holds a crate with a known vulnerability (e.g. `time` 0.1.43, RUSTSEC-2020-0071). | Demonstration |

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| Unaddressed RustSec advisories matching `Cargo.lock` | 0 | 0 | sca-sbom (cargo-audit) |
| Local target and hosted job run the same command | Pass | Pass | Inspection |
| Ignored advisory carries one-line rationale in `.cargo/audit.toml` | Pass | Pass | Inspection |
| A planted vulnerable crate fails the check | Pass | Pass | sca-sbom (cargo-audit) |

## Verification

- `make cargo-audit` on the local host, or a manual dispatch of `.github/workflows/ci.yml`.
