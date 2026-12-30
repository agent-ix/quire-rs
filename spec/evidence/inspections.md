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
| INSP-012 | NFR-011-AC-2 | Local run on macOS aarch64 (Apple M5 Pro), 2026-12-25 UTC | fb98f3bc34f9b920a7c44b14f6468bf8a860cc0b | Pass | `make fuzz` exited 0 (04:33Z to 04:54Z, build included). 19 targets, 60 s each, no crash: fuzz_apply_patch, fuzz_assurance_export, fuzz_coverage, fuzz_evidence_record, fuzz_extract_dsl, fuzz_extract_frontmatter, fuzz_extract_symbols, fuzz_lean_manifest, fuzz_load_manifest, fuzz_load_repo, fuzz_load_schema, fuzz_parse_document, fuzz_path_query, fuzz_resolution, fuzz_semantic, fuzz_trace_trailers, fuzz_traceability_model, fuzz_validate_extract_query, fuzz_writeback. The `fuzz_extract_symbols` seed check passed first (16 runs over 8 seeds). |
| INSP-013 | NFR-010-AC-4 | Local run on macOS aarch64, 2026-12-25 UTC | fb98f3bc34f9b920a7c44b14f6468bf8a860cc0b | Fail | `make semver-check` exited 2 on the clean tree, against v0.73.1 with the crate version still 0.73.1. Five major checks failed: `constructible_struct_adds_field`, `enum_no_repr_variant_discriminant_changed`, `enum_struct_variant_field_added`, `enum_variant_added`, `inherent_method_missing` (`InputContract::skeleton`). The gate fails until the version is bumped to allow the breaks (while 0.y.z the minor position, so 0.74.0); `CONTRIBUTING.md` requires that bump and a `CHANGELOG.md` entry before a release is tagged. Planted check: with the public module `audit_table` removed it exited 2 with 8 failures, adding `module_missing`, `enum_missing` and `function_missing`. |
| INSP-014 | NFR-004-AC-1 | Local run on macOS aarch64, 2026-12-25 UTC | fb98f3bc34f9b920a7c44b14f6468bf8a860cc0b | Pass | `make deny` exited 0 on the clean tree. |
| INSP-015 | NFR-004-AC-2 | Local run on macOS aarch64, 2026-12-25 UTC | fb98f3bc34f9b920a7c44b14f6468bf8a860cc0b | Pass | With a planted `GPL-3.0-only` dependency, `make deny` exited 2 and rejected `planted-gpl` by name. |
| INSP-016 | NFR-004-M-3 | Local run on macOS aarch64, 2026-12-25 UTC | fb98f3bc34f9b920a7c44b14f6468bf8a860cc0b | Pass | With a planted `GPL-3.0-only` dependency, `make deny` exited 2 and rejected `planted-gpl` by name. |
| INSP-017 | NFR-014-AC-3 | Local run on macOS aarch64, 2026-12-25 UTC | fb98f3bc34f9b920a7c44b14f6468bf8a860cc0b | Pass | `make cargo-audit` exited 0 on the clean tree (2 allowed warnings). With `time` 0.1.43 planted it exited 2 and named RUSTSEC-2020-0071. |
| INSP-018 | NFR-014-M-4 | Local run on macOS aarch64, 2026-12-25 UTC | fb98f3bc34f9b920a7c44b14f6468bf8a860cc0b | Pass | `make cargo-audit` exited 0 on the clean tree (2 allowed warnings). With `time` 0.1.43 planted it exited 2 and named RUSTSEC-2020-0071. |
| INSP-019 | FR-101-AC-8 | Claude, scan of the public API of `src/clauses/crosswalk_sets.rs`, 2026-12-30 UTC | 6dce6ff059346539c4a2f992ec324c92ee9c5512 | Pass | The public functions give a key, a validation result, a resolution (`resolve_crosswalk_set`) or an index of entries (`crosswalk_index`, `entries`, `at`). Between them, `CrosswalkResolution` and `CrosswalkEntry` hold clause references, an availability, a relation, an origin and a rationale. No public function in the crate takes a `CrosswalkSet`, `CrosswalkEntry` or `CrosswalkIndex` and gives a binding, discharge or compliance value. |
