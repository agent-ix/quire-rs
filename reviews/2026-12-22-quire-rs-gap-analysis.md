---
id: SR-20280
title: "Gap analysis of quire-rs: changes since the last certified baseline"
type: SpecReview
analysis: gap-analysis
date: 2026-12-22
scope: "diff fd204b779bba9f5a30fe37c21ca680bf3a38df98...419fa77b0604783f1b11ff2ba711503eac7dd615"
review_set: subset
relationships:
  - target: ix://agent-ix/quire-rs
    type: references
  - target: ix://agent-ix/quire-rs/FR-051
    type: references
  - target: ix://agent-ix/quire-rs/FR-069
    type: references
  - target: ix://agent-ix/quire-rs/FR-103
    type: references
---

# Gap analysis of quire-rs

## Summary

The verdict and numbered findings refer to [the audited source](https://github.com/agent-ix/quire-rs/tree/419fa77b0604783f1b11ff2ba711503eac7dd615) (419fa77b0). The follow-up below distinguishes changes on main from evidence collected at that revision.

Audit of the C and C++ symbol extraction, the versioned path queries and the schema-marked field references. Every changed criterion had a tagged test. Three wrong answers were reproduced with a built command line tool: a crash on valid deeply nested C, a path report that says `complete` over a document it could not read, and a test registration that counts although the file disables it. The reverse check found no changed module without a requirement and no stub.

## Verdict

**FAIL** at the audited revision. The review records 3 high, 4 medium, 2 low findings.

## Findings

| ID | Severity | Summary | Refs |
| --- | --- | --- | --- |
| FND-001 | high | A C or C++ file with a long else-if chain overflows the stack and aborts the whole run. Input: a valid C file with one function of 1,500 `else if` branches (a generated table). `symbols`, `matrix` and `coverage` exit 134 with no output for any file of the tree. Expected: the symbols of the file, or one diagnostic for it, and the results of the other files. Measured limit on an 8 MB stack: 1,425 branches pass, 1,474 abort. The recursive walk of the older adapters has the same fault: Rust aborts at 1,376 branches, TypeScript at 2,450, Python at 11,335. No writer with file access beyond the source author is needed. It aborts with any module, also one without C markers. Proof: reproduced. Proposed decision: fix-before-release. | FR-051-AC-9, FR-051-AC-60, src/symbols/c_family.rs (walk, Includes::visit, collect_c_definitions, find_main_definition) |
| FND-002 | high | A document whose frontmatter has no closing `---` is dropped and the path report still says complete. Input: the source document of a relationship, without its closing `---`. A reverse query from the target. Actual: status `complete`, member coverage `complete`, no path, no gap. Expected: status `partial` with a `partial_source` gap. The control with the closing fence gives one path. `load_member` degrades coverage only for `malformed: true`, and the walk sets that only for a complete block that is not a YAML mapping. An ordinary authoring error is enough. Proof: reproduced. Proposed decision: fix-before-release. | FR-103 (coverage of an unreadable declaration), FR-103-AC-4, FR-103-AC-5, src/path_query/load.rs:134 (load_member) |
| FND-003 | high | A C file that redefines RUN_TEST so that it runs nothing still has its functions counted as tests. Input: a C file that includes unity.h, has `#undef RUN_TEST` and `#define RUN_TEST(f) ((void)0)`, and registers a tagged function. Actual: `test_function`, criterion `tagged`, no warning. Expected: no test and an untagged criterion, because AC-62 says that a definition or undefinition of a framework macro in the file disables its classification. `registered_tests` does not read `includes.redefined`. The C++ path does. Tests exist only for the GoogleTest `TEST`. The matrix answer needs a module that declares trace markers for C. The modules installed for this audit declare none, and with those the criterion reads untagged with a no-symbol-bound warning. The wrong test_function kind in `symbols` does not depend on the module. Proof: reproduced. Proposed decision: fix-before-release. | FR-051-AC-62, src/symbols/c_family.rs:1035 (registered_tests) |
| FND-004 | medium | A tagged Unity test whose runner has another form loses its tag without any message. Input: a C file that includes unity.h with a tagged test function, and a runner in another file, a RUN_TEST in a helper or under `#ifdef`, a `main` under `#ifdef`, or UnityBegin()/UnityEnd(). Actual: a plain function, criterion `untagged`, no diagnostic in `symbols`, `matrix` or `coverage`. The exact runner form in the control binds the tag. For C++ the same loss gives an `uncounted-test` warning (AC-69). This needs a module that declares trace markers for C. Proof: reproduced. Proposed decision: stated-limit. | FR-051-AC-62, FR-051-AC-61, FR-051-AC-72, src/symbols/c_family.rs (unity_registrations) |
| FND-005 | medium | A C or C++ test that skips itself at run time counts as an active test. Input: a tagged Unity function whose body is `TEST_IGNORE();`, or a GoogleTest body `GTEST_SKIP();`. Actual: criterion `tagged`. `DISABLED_` names and IGNORE_TEST give `tagged-by-ignored-test`. Static reading cannot decide a conditional skip. This needs a module that declares trace markers for C and C++. Proof: reproduced. Proposed decision: stated-limit. | FR-051-AC-62, src/symbols/c_family.rs |
| FND-006 | medium | One macro that the grammar does not know can make a whole C or C++ file unread, with all its tests. Input: `EXPORT int go(void) { }`, a macro without a semicolon, or an `#ifdef` that splits a brace. The file gives one diagnostic and no symbols. In six open source trees 32 to 62 percent of the C and C++ files were unread, and in one of their test suites 704 of 1,634 TEST macros stood in unread files. The report is per file, on stderr. Proof: reproduced. Proposed decision: stated-limit. | FR-051-AC-9, FR-051-AC-67, src/symbols/c_family.rs |
| FND-007 | low | C++ files with other common extensions are ignored without a message. Input: `.C`, `.CPP`, `.c++`, `.H`, `.inl`, `.ipp` or `.tcc`. Actual: 0 symbols over 0 files, no message. AC-60 lists the accepted extensions. Proof: reproduced. Proposed decision: stated-limit. | FR-051-AC-60, src/symbols/mod.rs (language_of) |
| FND-008 | low | Reading time grows with the square of the number of declarations at file level. Input: one C++ file with 1,000, 2,000 or 4,000 tests. Time: 1.0 s, 3.8 s, 15.0 s (319 KB). A file with 20,000 tests (1.6 MB) had not ended after two minutes and was stopped. Proof: reproduced. Proposed decision: later. | NFR-019, FR-051-AC-60, src/symbols/c_family.rs (comments_above) |
| FND-009 | medium | After an edit, the test compares identity, relations and starting line. A change confined to the end line, leading line or column of an untouched symbol in that file could pass. | FR-051-AC-57, `tests/it/source_walk.rs:353–373` |

## Coverage

The following counts describe the original audit.

Scope: diff fd204b779bba9f5a30fe37c21ca680bf3a38df98...419fa77b0604783f1b11ff2ba711503eac7dd615

Plan completion: not assessed

- Requirements with changed criteria: 3 (FR-051, FR-069, FR-103), with 31 criteria in scope. FR-027, FR-085, FR-096 and FR-100 changed only in text that points to other requirements and have no changed criterion.
- Tag state of the 31 criteria: 31 tagged, 0 untagged, 0 stubs.
- Judged semantically (criterion, test assertions and code read together): 28 of 31.
- Not judged: FR-051-AC-57 (only its new part, the language of a `.h`, was judged, and not its older tests). FR-069-AC-57 (code and part of its tests read, not all tests). FR-103-AC-8 (it asks that the vectors work as plain test data for another consumer, and no other consumer was tried).
- FR-051-AC-9 is outside the changed criteria and was judged for FND-001 and FND-006 only.
- Outside this diff the computed matrix lists 64 untagged criteria among 113 requirements. They were not judged here.
- The findings were reproduced with a tool built from this commit. The test suite was not run. The Python binding tests were not judged. Mutation, proof, fuzz and wire format checks belong to another review.

## Follow-up on 2026-12-26

A fresh replay on the audited engine counted a Unity function as tagged
after the file replaced `RUN_TEST` with a no-op. The input used an explicit
C marker module. The comparison revision refuses these claims and expects
one diagnostic in `tests/it/c_cpp_symbols.rs:1032–1060` (#865, #911).
An unclosed frontmatter fence now produces a named gap in
`tests/path_query_corpus.rs:643–644` (#863). The iterative walk in
`src/symbols/c_family.rs:618` and the 20,000-level cases in
`tests/it/deep_nesting.rs` address FND-001 (#862). The separate approval of
the changed requirements remained open at the time of review.

The follow-up examined the three criteria left open by the original reading.
FR-051-AC-57 has the test gap in FND-009. FR-069-AC-57 has both positive
and refusal cases in `tests/it/semantic_contract.rs:703–1212` against
`src/loader/compile.rs:482–505`. For FR-103-AC-8, an independent JSON
read found 46 distinct vector IDs, including eight errors. Each vector
specifies seeds, steps and exactly one expected result or error.
`tests/path_query_vectors.rs:134–196` compares ordered results. No second
traversal implementation was run.

### Recomputed matrix

The archived Quoin build at `5ed9accc1` reproduced the original criterion IDs
and static statuses. The same tool read [the comparison tree](https://github.com/agent-ix/quire-rs/tree/4d19efb90033b10d84f849625d1ba63a0f7b3a94) (`4d19efb90`).
Both rows count the whole repository. Changes in the population can change
these totals. A tag alone gives no evidence of a passing execution.

| Tree | Criteria | Tagged | Untagged | Ignored only | Method without symbol | Retired |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Audited | 1612 | 1371 | 64 | 0 | 138 | 39 |
| Comparison | 1827 | 1602 | 40 | 2 | 144 | 39 |

The original critical-criterion sample had 26 entries, including 4 gaps or skips.
The release review keeps skipped and unmet checks open as evidence gaps.
The comparison was a static scan and focused reading. No full suite ran.
