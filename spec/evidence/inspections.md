---
id: INS-001
title: "Build check and workflow run record"
type: Inspections
---

## Inspections

| ID | Obligation | Who | Commit | Verdict | Note |
|----|------------|-----|--------|---------|------|
| INSP-001 | FR-023-AC-6 | GitHub Actions, wheels.yml run 46166171091 | 961e03f552a611329c0498c195f0678c2772a17e | Pass | The `abi3 import (Python 3.12)` and `abi3 import (Python 3.13)` jobs succeeded. |
| INSP-002 | NFR-016-AC-3 | GitHub Actions, wheels.yml run 46166171091 | 961e03f552a611329c0498c195f0678c2772a17e | Pass | The same two jobs. |
| INSP-003 | NFR-016-M-3 | GitHub Actions, wheels.yml run 46166171091 | 961e03f552a611329c0498c195f0678c2772a17e | Pass | The same two jobs: one wheel, two CPython minor versions. |
| INSP-004 | NFR-018-M-2 | GitHub Actions, sanitize.yml run 46166176269 | 961e03f552a611329c0498c195f0678c2772a17e | Pass | The `Python extension ASAN` and `Rust corpus TSAN + ASAN` jobs succeeded. |
| INSP-005 | FR-046-AC-4 | GitHub Actions, ci.yml run 49031979904 | c2e00cf8d67a37266934ccb2638a59f733d46d62 | Pass | The `Wasm feature check` step of the `Rust Checks` job succeeded. The run as a whole failed in its perf and mutation jobs. |
| INSP-006 | NFR-003-M-3 | GitHub Actions, ci.yml run 49031979904 | c2e00cf8d67a37266934ccb2638a59f733d46d62 | Pass | The `Lint` step of `Rust Checks` compiled the default build and succeeded. |
| INSP-007 | NFR-006-M-3 | GitHub Actions, ci.yml run 49031979904 | c2e00cf8d67a37266934ccb2638a59f733d46d62 | Pass | The `Lint` step ran clippy with `-D warnings`, the `disallowed-types` rule included. |
| INSP-008 | NFR-004-AC-1 | GitHub Actions, ci.yml run 49031979904 | c2e00cf8d67a37266934ccb2638a59f733d46d62 | Pass | The `License Check` job ran `cargo deny check licenses`. |
| INSP-009 | NFR-004-M-1 | GitHub Actions, ci.yml run 49031979904 | c2e00cf8d67a37266934ccb2638a59f733d46d62 | Pass | The `License Check` job. |
| INSP-010 | NFR-004-M-2 | GitHub Actions, ci.yml run 49031979904 | c2e00cf8d67a37266934ccb2638a59f733d46d62 | Pass | The `License Check` job. |
| INSP-011 | NFR-014-M-1 | GitHub Actions, ci.yml run 49031979904 | c2e00cf8d67a37266934ccb2638a59f733d46d62 | Pass | The `Cargo Audit (RUSTSEC)` job succeeded. |
| INSP-012 | NFR-009-AC-8 | GitHub Actions, ci.yml run 49031979904 | c2e00cf8d67a37266934ccb2638a59f733d46d62 | Pass | The `Lint`, `License Check` and `Cargo Audit (RUSTSEC)` results of this run, on the toolchain of `rust-toolchain.toml`. |
