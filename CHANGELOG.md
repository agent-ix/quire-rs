# Changelog

All notable changes to `quire-rs` are documented here. Format follows
[Keep a Changelog](https://keepachangelog.com/) loosely. Version
numbers follow semver — pre-1.0, breaking changes may land in minor
bumps; once 1.0 ships, semver is strict.

## [Unreleased]

### Facts of a record (FR-106)

- **Changed:** `shown_facts` counts fewer records. A comment, headings without text, a table without rows, a list or checklist of placeholders, marks alone such as `-`, and a placeholder of a required field such as `TBD` no longer show a fact, nor does a link whose target is blank, a placeholder or holds a `{{ … }}` marker. A whole table row shows a fact when one of its cells does. A link row in a comment or a fenced code block does not count, and one in a second table under `## Relationships` now does.
- **Changed:** a field without `multiple: true` shows a fact by the value that `extract` gives, not by a later one.
- `is` compares a boolean or a number by its text, so `is: ['true']` works.
- A blank or padded name of an evidence kind or a fact fails its manifest.

### A field can hold a day (PLAT-3345)

- `Date` is a kernel scalar: a calendar day (`YYYY-MM-DD`) with no time zone. A `Properties` type cell, a `sysml` attribute, an operation parameter and `Returns:` accept it (FR-070-AC-15). It takes no unit.
- The embedded semantic-core schemas are version 0.4.7. A `$ref` to an earlier version still resolves to the embedded file.
- `Constraint` and `ConstraintKeyword` have the new variant `NotEnumValues`, a constraint kind semantic-core publishes since 0.4.6. No constraint cell writes it. An exhaustive match must add it.
- A bundle artifact named `Date` is no longer reached by the bare token `Date`, because a kernel scalar name comes first.
- **Changed:** a key of `semantic.imports` must be a package identity, `<owner>/<name>` in lower case, with further `/<name>` segments allowed. Another key, such as `units`, is refused with `semantic.invalid-value` (FR-069-AC-60).

### Exemptions, rules for every link, records kept apart, and names in tables (PLAT-3337, PLAT-3340, PLAT-3344, PLAT-3346)

- A `required_relations` entry can declare `unless: {field, values}`: a document whose frontmatter field holds one of the values is exempt, and one that states nothing is still obliged (FR-058-AC-57 to AC-62).
- A `required_relations` entry can declare `every: true`: each linked record of a `to` archetype must pass `to_where` and `to_require`, not only one. Each that fails is a finding that names it and its value. A link to a record of another archetype is not counted and is no kind mismatch (FR-058-AC-63 to AC-68).
- **Changed:** flow rules read links stated as `## Relationships` rows, as the other declarations that name verbs do. A record whose links are rows was accepted unchecked; it can now get a finding, and the flow report lists those links (FR-096-AC-31, AC-32).
- A `link_agreement` entry can declare `rule: different`: a record and the records it links to must not name the same subject. Its `link` can be a list of two steps, the second followed from each record that the first reaches (FR-109-AC-8 to AC-12). An entry without these keys gives the same findings as before.
- A module can declare `traceability.row_names`: a name in a table cell, or the one line of a section, must be a row of a table in the same document (FR-110).
- A module can declare `traceability.single_owner`: a value that the linked records of one document list must be listed under no other document (FR-111).
- The model-level `exclude` is matched against a document's path below the root of its own member when a check compares records of several members, `field_consistency` included (FR-091-AC-20, FR-111-AC-8).
- A finding of a check that compares records names one that states no `id` by its uuid or its path, not as `''`.
- A `row_order` or `lists` cell with two links and no space between them, `[A](#a),[B](#b)`, is reported as naming no loaded document. It was read as its first link.
- `TraceabilityModel` has the new fields `row_names` and `single_owner`, `RequiredRelation` has `unless` and `every`, `LinkAgreement` has `rule`, and `DeclarationKind` has the variants `RowNames` and `SingleOwner`. `LinkAgreement::link` is now a `Vec<RecordLink>`. A struct literal or an exhaustive match must add them.
- Two proposed records, FRR-005 and FRR-006, rate the process risk of FR-105 to FR-112. No person has reviewed them.
- An engine before this version refuses a manifest that uses any of these keys. So upgrade the engine before the modules that use them.

### Flow rules that read the label of a field, and records that describe one (PLAT-3330)

- A flow rule's `path` can have three steps. So a rule can follow a connection to the record it carries, and from there to the label of one of the record's fields (FR-096-AC-6, FR-096-AC-33).
- A module can declare `traceability.described_fields`: a record that describes a field of another record must link to the same records of the declared archetypes as the field's link column (FR-112).
- `TraceabilityModel` has the new field `described_fields`, and `DeclarationKind` the variant `DescribedField`. An engine before this version refuses a manifest with this key or with a path of three steps.

### Crosswalk sets

- A module can list crosswalk sets under `crosswalk_sets`: files that map the clauses of one clause set to those of another, with a key, rights and provenance of their own (FR-101). The requirement was withdrawn on December 26 and is restored. An engine before this version refuses a manifest with this key.
- `resolve_crosswalk_set` says whether both clause sets are loaded and names the clauses they lack. `crosswalk_index` looks up inline crosswalks and crosswalk-set rows from either end. Neither says that one clause closes another.
- Of two sets with one key, `crosswalk_index` and `resolve_crosswalk_set` take the first, as the registry does.
- A load error for a value of the wrong JSON type in a clause-set or crosswalk-set file names the place and no longer shows the value, which may hold clause text.
- `DuplicateClauseSet` writes the key as `authority/id@version`, like every other message.
- `check_publishable` also reports a crosswalk set with `rights.text: licensed`. `RestrictedClauseSet` has the new field `kind`, and `LoadedModule` and `Manifest` the new field `crosswalk_sets`. A struct literal must add them.
- `ClauseSetKey` displays as `authority/id@version`, and `ClauseRef` is ordered.

## [0.75.0] — 2026-12-28

### Links of one field (PLAT-3330)

- A module that names `field-links` in `semantic.mappings` can link one field of an artifact to other artifacts: a column of the typed `Properties` table whose header is a verb of the type's `allowed_links`, for example `Carries` for `carries`, holds the ids the field links to. The record has them under `model.fieldFeatures[].links` (FR-075-AC-33 to AC-36).
- Declarations that name verbs, flow rules included, read each item as an edge from the document that holds the field (FR-058-AC-56, FR-096-AC-30). Path queries do not.
- `FieldFeatureDecl` has the new field `links`, and `FieldsOutcome` the new fields `links_unavailable` and `resolved_references`. A struct literal must add them.
- An engine before this version ignores the token and refuses the column. So upgrade the engine before the documents that use it.

### Tests of another repository's criteria (NFR-140)

- 0.74.0 left a test out of the coverage matrix when its trace id named a criterion of another repository in the scope, so the criterion read as untagged. The matrix lists such a test again.

## [0.74.0] — 2026-12-27

### Table rows that no table holds (PLAT-3233)

- **Changed:** a line that looks like a table row but is in no table, for example below a blank line, is an error in every section whose table rows are read into a record (FR-010-AC-13). It was dropped in silence, so a record could pass without a failed step. Record sections, `Properties`, `Relationships`, operation parameters and declared model tables report `semantic.row-outside-table`; other `table_row` locators report reason `assert` (FR-032-AC-16). A document that passed can newly fail. Join the row to its table, or put an example in a code block.

### A redefined Unity macro (PLAT-2608)

- In 0.73.0 and 0.73.1, built with `c-symbols`, a C file that defines or undefines `RUN_TEST`, `UNITY_BEGIN` or `UNITY_END` could show a criterion as tagged by a test that never runs: its registrations still made tests. Such a file now holds no Unity test (FR-051-AC-83). Check C coverage results of those two versions again.
- The finding for a GoogleTest, CppUTest or Unity fixture macro that the file defines or undefines names the line of the directive.

### Field limits, row order and link agreement (PLAT-3233)

- A module can declare `traceability.field_limits`: an amount or a time a record states is held at or below a limit on the same record or on one it links to, for example a measured time against a target, or an end date against a start plus an interval (FR-107). A value that is missing or unreadable, and a link that reaches nothing, is a finding.
- A module can declare `traceability.row_order`: the order a table states is held to the links between the records it lists; an omitted, repeated, unknown or cyclic record is a finding (FR-108).
- A module can declare `traceability.link_agreement`: the records a record links to must concern the same subject it does, through their own links or as rows of a table (FR-109). A missing, ambiguous or dangling link is a finding.
- **Changed:** every declaration that names verbs reads `## Relationships` rows as edges (FR-058-AC-54, AC-55). `acyclic_edges` already read them, and now also follows rows whose target kind validation refuses. A `required_relations` entry is satisfied by a row, so a document whose link is a row is no longer reported; a row to an archetype outside `to` is reported as `target-kind-mismatch`. The relation report and the assurance availability read the same edges, and the availability now also reads inverse-authored edges.
- `TraceabilityModel` has the new fields `field_limits`, `row_order` and `link_agreement`, and `DeclarationKind` the new variants `FieldLimit`, `RowOrder` and `LinkAgreement`. A struct literal or an exhaustive match must add them.

### Evidence kinds

- A clause can ask for a kind of evidence and the facts it has to show, with `needs`, instead of naming record types. A manifest declares kinds under `evidence_kinds`, and a type says with `provides` where its records hold each fact (FR-106).
- `shown_facts(archetype, document)` gives the facts that one record shows. `Registry::evidence_kinds()` and `CompiledArchetype::provides()` give the declarations.
- An engine before this version refuses a manifest with `evidence_kinds` and ignores `provides`. It ignores `needs` too, unless it checks clause-set members (PLAT-2959), and then it refuses the clause set. So upgrade the engine before the modules that use them.

### Blank and frontmatter-less records in path queries (PLAT-3218, PLAT-3219)

- A path query is `partial` with `partial_source` for a document file that is empty or holds only white space, and for a file of prose without frontmatter in a record folder (FR-103-AC-13). It was `complete`.
- `Diagnostic::DocumentWithoutFrontmatter` has a new field `blank`. A caller that builds the variant, or matches all its fields, must add it.

### Tests that never run, and unread criteria (PLAT-3192, PLAT-3193)

- A test that never runs (`#[ignore]`, `#[cfg(any())]`, a `cfg_attr` ignore, an ignored or compiled-out module or file, and the other languages' skip forms) backs nothing in coverage (FR-050-AC-88). A test that runs under some condition only is `gated`: a new field on symbols and binders, and a new `coverage_matrix` status (FR-051-AC-27, AC-113).
- A requirement whose criteria were not read, for example under a misspelled `Acceptance Criteria` heading, is in `unread_documents` with reason `criteria-not-read`, so a strict verdict fails (FR-050-AC-89). A table under a misspelled second or optional criteria heading is named too.
- `it.skipIf(true)` never runs. A C or C++ symbol under `#ifdef`, and a test of a cargo target with `required-features`, is `gated` (FR-051-AC-115).

### Odd input: repeated names and comment openers (PLAT-2708)

- `update_section` and `update_block` return `QuireError::AmbiguousTarget` (Python `QuireValidationError`) and write nothing when more than one section answers to the name; they wrote to the first.
- Coverage reports `repeated-row-id` for an id that one trace target mints on two lines of one document, and `strict_decision` fails it with `repeated-row-ids` (`StrictCause::RepeatedRowIds`). A strict run that passed can newly fail.
- A `<!--` in an inline code span, or one after other text that nothing closes, is text: it hides no heading, stray row or prose.

### Undeclared clause-set members (PLAT-2959)

- A clause-set file with a member that `schemas/input/clause-set-v1.schema.json` does not declare now fails to load, at every level of the file (FR-073-AC-15). A JSON file that gives a key twice now fails too (FR-073-AC-16), and so does a file that cannot be read whole, such as one with a YAML tag or a lone surrogate (FR-073-AC-18). A clause `title` is a declared member and still loads.

### Declared reference fields (PLAT-2916)

- A frontmatter field that a module declares through `body_extraction.emit_edges` with a `frontmatter_field` target gives the same edges, findings and coverage rows as `ix://` body links, scalar or list (FR-026-AC-15, AC-16). `Spec::with_reference_fields(registry)` gives that edge set to a caller that reads edges itself.
- `emit_edges` reads each element of a frontmatter list; it dropped the list before. A whole-value `{{ … }}` marker is no target (FR-011-AC-19).

### A criterion of an unread requirement (PLAT-2550)

- `impact` reports a link to a criterion, such as `FR-902-AC-1`, as `unavailable_specification` when the id of its requirement is in `unavailable_spec_ids` and not in `available_spec_ids`. It was `unresolved_id` (FR-099-AC-8).

### Large source files (PLAT-2763)

- Extracting one file and binding its tags takes time in proportion to the size of the file. It grew with the square of the number of declarations in Rust, Python, TypeScript, JavaScript, C, C++ and shell files (FR-051-AC-112). `cargo bench --bench symbols` gives the times.

### A member's semantic bundle index (PLAT-3052)

- `Spec::member_semantic_index(member, registry)` returns the `BundleIndex` corpus validation checks that member against.

### AP-201 follow-up review findings (PLAT-2550)

- A TypeScript `trace` marker with a template literal, alone or in a list, or with a dotted name in a list, binds its ids.
- `validate_bundle` warns `unknown-type` for a document whose `type` differs from an archetype's name only in letter case. A run that fails on warnings can newly fail.
- Where documents are loaded, none has a numbered id and no `id_pattern` names a kind, a file without frontmatter such as `ISO-9001.md` (kind `IEC`, `IEEE`, `ISO`, `ISO-IEC` or `RFC`) is no longer unread; one that states another id, such as `FR-002` or `SENSOR-1`, still is.

### Unread inputs and trace markers: review findings (PLAT-2550, PLAT-2556)

- With no `id_pattern`, only the kinds of the loaded documents make a file without frontmatter unread, so a page such as `ISO-9001.md` beside them is not one.
- A path query names unread paths from the repository root, so the model's `exclude` globs apply to a walk rooted below it. A loaded document whose relationships cannot be read is named the same way, and once.
- A TypeScript call in a helper that is assigned to a name or an object property, or in the constructor of an unnamed class, no longer backs the test around it. Coverage can drop: put the marker in the test body.
- A Python comment above the first statement of a class or block, or trailing a decorator, is read as part of that declaration.
- The `trace-id-outside-marker` finding writes a comment template with bare ids, and names the trace marker on a function that a `fuzz_target!` calls.

### Authoring skeleton renamed to authoring template (PLAT-3109)

- **Breaking:** `InputContract::skeleton()` is `InputContract::template()`, and
  the Python binding `quire.input_skeleton` is `quire.input_template`. The
  emitted comment reads "authoring template"; nothing else in the output
  changes.

### Declared ids for library consumers (PLAT-2726)

- `compute_coverage_with_declared_ids` returns the coverage report and every id
  the corpus states as its own, the set that `untracked_symbols` is decided by
  (FR-050-AC-86). The `quire coverage --json` payload is unchanged.

### A unit is accepted on `Timestamp` (PLAT-3104)

- `Timestamp [<unit>]` is no longer `UNIT_NOT_ALLOWED` (FR-070-AC-16), matching
  filament-core-data FR-032. The diagnostic message lists `Timestamp`.

### JavaScript source is read (PLAT-1667)

- `.js`, `.mjs`, `.cjs`, `.jsx`, `.mts` and `.cts` files are read by the
  TypeScript adapter, with language `typescript`, so trace tags in them bind
  (FR-051-AC-94).
- Minified JavaScript (`*.min.js` and the like, or a line over 50,000 bytes) is
  not read and is reported as `source-kind-not-read` (FR-051-AC-95). It is
  listed in `unread_sources`, and it leaves an impact selection incomplete only
  when it changed or names a looked-up id.
  Strict checks (`require_all_read`, assurance export) refuse when a JavaScript
  file is listed in `unread_sources`.
- `ix.trace(...)` binds where the file declares `const ix = require("...")`.

### Frontmatter keys, inspection records, wrapped statements (PLAT-2901, 3051, 1178, 1470, 2660, 2753)

- `1:` beside `1.0:` is now reported as a repeated frontmatter key, as Quoin
  does. A key whose text does not fit its tag, such as `!!int x`, makes the
  block `Malformed` (FR-006-AC-10, AC-11).
- `coverage_matrix` has a new status, `inspection-record`, for an untagged
  criterion that a `Pass` row of an `Inspections` document names and no `Fail`
  row does. It is not backing. A consumer that matches the status enum needs the new arm
  (FR-050-AC-85).
- A reference that names a metric row (`NFR-001-M-1`) is no longer reported as
  dangling where its declaration reads that document's archetype (FR-049-AC-36).
- An EARS statement wrapped over several lines is read as one (FR-042-AC-12).
- An `-ing` word in an aside between em dashes no longer opens the oracle span,
  and spans carry no leading or trailing dash (FR-052-AC-22).
- The walk bench reports parallel efficiency and states no floor on it. The
  perf job fails on a bench with no stored baseline; only a run dispatched with
  `seed_baseline` saves one, without comparing (NFR-015-AC-2, NFR-002-AC-2).

### A clause can be marked as not excludable (PLAT-2991)

- A clause may carry `notExcludable`, the reason nobody may exclude it
  (FR-073-AC-14). Quire carries the text; a discharge consumer applies it. The
  public `Clause` struct gains the field `not_excludable`.

### A trace marker binds from its test, not from its text (PLAT-2556)

In Rust, Python and TypeScript a marker that was commented out, quoted in a
string or docstring, or written on a function nested in a test backed a
criterion, in every release up to 0.73.1. A declared marker now counts only
where the language makes it a marker of that test (FR-051-AC-76 to AC-79), so a
criterion can lose its backing and `coverage --strict` can fail where it passed.

What to do: compare `coverage --json` before and after. For each criterion that
lost its backing, write the marker on the test itself, as an attribute, a
decorator or a call in its body. A comment form binds only from the comment
block above a test, and only when its pattern or `template` writes the comment
opener (`/// Trace: {ids}`). Other forms that changed:

- A marker on a statement or nested item inside a Rust test, or inside a
  function or class declared in a TypeScript test, no longer binds.
- A `#[trace]` on a function that a `fuzz_target!` does not call by its bare
  name no longer reaches the target.
- A TypeScript member call is a marker only on a whole-module import name, and a
  call with a computed argument is no marker.
- An `rstest` or `wasm_bindgen_test` function is now a test, so an `implements`
  attribute on it no longer binds.
- A path-qualified attribute such as `#[ix_trace_rs::trace(..)]` now binds
  (FR-051-AC-82), so backing can also appear.

### A module reads only files below its own root (PLAT-2562)

- A `frontmatter_schema_ref`, `data_schema`, `record_validation` or `clause_sets`
  reference, a linked `manifest.yaml`, a linked sibling of a schema and a `file:`
  URL in a schema can no longer reach a file outside the module root. The refusal
  holds `path '<reference>' leaves the module root` (FR-013-AC-24 to AC-28).
- A manifest key that is absolute, holds `..` or starts with a URL scheme is
  refused, also when it would end inside the root.
- A `frontmatter_schema_ref` may still name a file of another module, such as
  `../<module>/schemas/shared.json`, when that module is in the same load: below
  one of its search roots, or in the same `load_module_set`. The file must end
  inside that module after every link. `load_module` reads one module, so it
  refuses the reference: use `load_module_set` with both (FR-013-AC-32, AC-33).
- A directory with any entry named `manifest.yaml` is a module. A linked
  manifest that ends at nothing or at a directory, and a manifest that is a pipe
  or a directory, now fail the load where the module was reported as having no
  manifest or was passed over (FR-013-AC-26, AC-31).
- No release up to 0.73.1 has this check, so a module could make Quire read a
  file outside the module root. It was shown with `quire` 0.54.3 and with builds
  of 0.58.0 and of 0.59.0 made before the fix.
- A refused `$ref` under the module's schema base quotes the `$ref` as written,
  not the path derived from it (FR-013-AC-25).
- An inline module and an object type handed to the extraction API read no
  `file:` URL (FR-013-AC-29). `compile_schema`, for a caller's own schema, reads
  them as before.

### C# source symbols (PLAT-2996)

- The opt-in `csharp-symbols` feature reads `.cs` files: types, members and the tests of
  xUnit, NUnit and MSTest (FR-051-AC-96). A `trace_tags` form for `csharp` declares
  `syntax: csharp_attribute` and matches one attribute (FR-051-AC-97). Code that no build
  compiles binds nothing (FR-051-AC-98), and a file that is not read whole is listed as
  unread (FR-051-AC-99). Impact analysis covers C# (FR-099-AC-27).

### Go change impact (PLAT-2651)

- `impact::analyze` covers `.go` files in a build with `go-symbols` (FR-099-AC-30): changed
  symbols, the tests of their ids, unlinked symbols and wrong tags. Symbols of a generated
  file are not reported as unlinked. A file that the `go` command ignores is not analyzed.
- The new filter kind `go_test` holds the arguments of `go test` that run one test, with the
  module folder and the build tags it needs (FR-099-AC-31). `SelectedTest` has the new field
  `not_runnable`, which says why a Go test has no filter. A `SourceSnapshot` must hold the
  `go.mod` files of the repository for this.
- Caller following covers Go (FR-099-AC-32): plain calls, calls into another package of the
  module, and method calls on a variable whose type the same function writes. Every other
  call is listed as unresolved.

### Go source symbols (PLAT-2648)

- The opt-in `go-symbols` feature reads `.go` files: functions, methods, package-level
  types, and the tests, benchmarks and fuzz targets that the `go` command runs
  (FR-051-AC-105, AC-106). A `trace_tags.markers` form for `go` declares `syntax: go_call`
  and matches one call in the body of a test (FR-051-AC-107); a call with an id that is no
  string literal binds nothing and is reported as `marker-id-not-literal` (FR-051-AC-108).
  An `implements` form declares `syntax: comment` and matches one `//` line above the
  declaration (FR-051-AC-109).
- Go files under `vendor`, `testdata` or a name that starts with `_` are not read and are
  counted in `excluded_source_files` (FR-051-AC-110). A file with a syntax error anywhere
  is listed as unread. That holds for Go 1.26 `new(value)` and Go 1.27 generic methods too,
  which the grammar does not know (FR-051-AC-111).
- `SourceLanguage` and `TraceMarkerSyntax` have new values, `SourceFile` the new field
  `unread_calls` and `SymbolGraph` the new field `call_findings`.

### Java source symbols (PLAT-2995)

- The opt-in `java-symbols` feature reads `.java` files: types, methods, constructors and
  the tests of JUnit 4, JUnit 5 and TestNG (FR-051-AC-100). A `trace_tags` form for `java`
  declares `syntax: java_annotation` and matches one annotation (FR-051-AC-101). A file with
  a syntax error anywhere is listed as unread; Java 25 `import module` lines are read, but
  statements before `super(...)` still count as an error (FR-051-AC-102). Impact analysis
  covers Java (FR-099-AC-28).
- With the new parser revision, an error in the header or the members of an `enum` or an
  `interface` that is declared inside a TypeScript function makes that file unread. It was
  read without that declaration before.
- A TypeScript interface with an optional property named `abstract` no longer makes its file
  unread (FR-051-AC-103).

### Ada and SPARK source symbols (PLAT-2672)

- The opt-in `ada-symbols` feature reads `.ads` and `.adb` files: packages, subprograms
  and tests (`Run_Test` and AUnit `Test_Caller` registrations included), with tags in the comment block above a declaration (FR-051-AC-84,
  FR-051-AC-85). A file that is not read whole yields nothing and is listed as unread
  (FR-051-AC-86). A build without the feature reports Ada as unavailable. Impact analysis
  does not cover Ada and reports a changed Ada file as `uncovered_language`.

### A `section_body` value keeps its subsections (PLAT-2902)

- A `section_body` locator reads to the next heading of the same or a higher level
  (FR-011-AC-24). It stopped at the first deeper heading, so an authored subsection was
  absent from the extraction record with no diagnostic. A section with no deeper
  heading reads as before.
- The `content` of a `heading` iteration unit holds the unit's subsections the same way.
- A value is a `{{…}}` placeholder only when it is markers and whitespace alone. One that
  began with a marker and ended with another was dropped with the text between them.
- The wider value is what `extract`, the record checks and the `matches`, `choices`,
  `id_pattern` and `regex` rules of that locator see.
- A required section whose text is all under deeper headings now passes. One that holds
  only heading lines is `empty`, and one whose only text is placeholder is
  `placeholder` (FR-032-AC-15).

### Change impact analysis (PLAT-2528)

- `impact::analyze` covers TypeScript (`.ts`, `.tsx`), Python (`.py`), C and C++ as
  well as Rust: changed symbols, edited tests, tests selected by exact id, related
  code, and unlinked, non-binding and unresolved-id findings (FR-099-AC-12,
  FR-099-AC-14, FR-099-AC-18, FR-099-AC-19).
- C and C++ need `c-symbols` and `cpp-symbols`. Without them a changed C or C++ file
  has the status `language_not_in_build` (FR-099-AC-20). A repository that holds a C or
  C++ file then gives a `LanguagesUnavailable` finding for every change, because a test
  in that file could be missed.
- A changed test whose tag names no requirement of the supplied specification gives
  an `UnresolvedId` finding, in Rust too (FR-099-AC-13). It gave none before.
- A change of a tag, attribute or decorator line alone changes the symbol below it.
- **Breaking:** `SelectedTest::filter` is a `TestFilter`, which names its runner: a
  Rust test name, a pytest node id, a title pattern for `-t` of vitest and jest, a
  name or pattern for `--gtest_filter`, the same for a disabled test, the arguments of
  a CppUTest program, or inexpressible (FR-099-AC-15, FR-099-AC-21). The JSON gains `filter_kind`; `filter` stays a string
  and is absent when no filter can be expressed.
- **Breaking:** `ImpactReport::changed_files` gives the analysis status of each changed
  file on each side, so that "checked, nothing found" differs from "not checked"
  (FR-099-AC-17). JavaScript and other languages have the status `uncovered_language`
  and an `UnsupportedSource` finding.
- **Breaking:** `CallerSearch::status` says whether callers were searched. They are
  for Rust only (FR-099-AC-16).
- **Breaking:** `ImpactFinding::UnreadTags` reports a changed test in a language for
  which the module declares no `verifies` form.
- **Breaking:** `ImpactFinding::UnreadTestTag` and `ImpactFinding::UnreadLanguageTags`
  report test tags for a selected id that were not read, in unchanged files too
  (FR-099-AC-23). Every file in an uncovered language that names such an id gives an
  `UnsupportedSource` finding, except documents, data and QSL.
- **Breaking:** a changed line of a test suite, fixture or Unity hook selects the tests
  found to run it, with `ImpactReason::SharedTestCode`, and gives the finding
  `ImpactFinding::SharedTestCodeChanged`: run the whole suite. A TypeScript `describe`
  block that shows all its tests gives no such finding. A line without any outcome, such
  as a constant in a C++ namespace, is an unmapped change (FR-099-AC-25).
- A changed blank line is no unmapped change, in Rust too, unless it is in a string or a
  comment, directly below a comment, or after a continued line (FR-099-AC-2).
- A test that only loses lines is selected, and a symbol that loses its tag by a
  deletion is unlinked, in Rust too.
- A Unity test that another supplied file or a helper of `main` registers is a test
  (FR-099-AC-24). A file that defines or undefines `RUN_TEST` itself registers nothing
  and gives a finding.
- A C file that includes `unity_fixture.h` is read with the macros of the Unity fixture
  extension: `TEST` and `IGNORE_TEST` give the tests `group.name`, and a change of a
  `TEST_SETUP`, `TEST_TEAR_DOWN` or `TEST_GROUP_RUNNER` selects the tests of its group
  (FR-051-AC-104, FR-099-AC-29). Without the include, a body under one of these macros
  gives an `ExtractionUnavailable` finding.
- A line that a test or linked symbol shares with other code is an unmapped change.
- `impact::covered_language` names the language of a path that impact analysis covers.
- An id on an exported TypeScript class or a first-line suite belongs to that symbol in
  trace search, not to the file (FR-077-AC-2).
- A language left out of the build no longer stops test selection in the others.

### C and C++

- A `trace_tags.markers` or `trace_tags.implements` form for `c` or `cpp` can declare
  `syntax: c_macro`, which reads a macro invocation above a definition,
  `IX_IMPLEMENTS("FR-007-AC-1");`, also in a C++ class body (FR-051-AC-91 to
  FR-051-AC-93, PLAT-2994). The pattern matches the invocation through its semicolon.

These hold for a build with `c-symbols` or `cpp-symbols` (PLAT-2522, PLAT-2536,
PLAT-2537).

### Fixed

- A C or C++ file is read when a macro name stands in a class head
  (`class LAMP_API Lamp : public Device`), alone in a class body (`Q_OBJECT`,
  `Q_PROPERTY(...)`, `signals:`, `public slots:`) or among the specifiers of a
  function or variable (`LAMP_API void f();`) (FR-051-AC-73). One such name made the
  whole file unreadable, or left the class out with a warning. No macro is expanded:
  the file is read with these names replaced by spaces. A file that was read without
  an `unnamed-declaration` warning gives what it gave before, and no symbol or claim
  of the reading before is lost (FR-051-AC-74).
- A recursive schema over a deeply nested value no longer overflows the stack and ends the
  process, in every build: the value is validated on a stack sized for it, and a value nested
  deeper than 160 arrays and objects is reported as not validated. A wasm build has no larger
  stack and reports more values as not validated once a recursive schema is compiled
  (FR-069-AC-59).
- A clause that does not apply names the context values that decided it, such as
  `wireless-access is "absent"`, in `reasons` of the `clause-binding-v1` report
  (FR-073-AC-13). The list was empty before, so no report could say why a clause does
  not apply.
- An unnamed `typedef struct { … } name_t;`, and the same for a union or enum, is
  a container named `name_t`, so a trace mark above it binds (FR-051-AC-60,
  FR-051-AC-61, PLAT-2832). It was listed nowhere and its mark was dropped.
- A source file with deep nesting is read (FR-051-AC-75, PLAT-2550). In
  releases 0.47.0 to 0.73.1, in every build and language but shell, it overflowed
  the stack and ended the process, and nothing was reported for the repository. On
  an 8 MiB stack a file of 5 KB could do so:
  about 1,200 chained calls (`b.a().a()`) or `else if` branches in TypeScript and
  Rust, and 2,400 operators, brackets or parentheses; 1,460 `else if` branches or
  2,930 operators in C and C++; 11,250 operators or brackets in Python. A smaller
  stack, such as that of a spawned thread, held less. A file with more than 4,096
  declarations nested in one another, or as many curried calls in TypeScript, is
  reported as unreadable, and the others are read.
- The Python binding refuses a value nested deeper than 128 levels, or one that holds
  itself, with a `ValueError` (FR-023-AC-8). It overflowed the stack before.
- A chain of `$ref`s through more than 128 schema files of a module, or a schema that
  nests deeper than 256 levels when each `$ref` is followed, is refused with
  `semantic.schema-ref-depth` (FR-069-AC-58, PLAT-2910). It overflowed the stack
  before.
- Caller search needs memory in proportion to the file (FR-099-AC-22). Generic
  callees inside one another, chained calls and calls below nested modules took the
  square of it. A callee beyond 1 MiB of repeated text is listed as `...` and its last
  name.
- A C++ header named `.h` is read as C++ in a build with both features when the C
  grammar cannot read it, or reads it with a fault and C++ finds a symbol that C does
  not (FR-051-AC-71). A class with a base, a template or an `enum class` made the
  whole header unreadable, and a plain class or a namespace was left out with a
  warning. The symbols of such a header have the language `cpp`, so a trace tag in it
  needs a `cpp` tag form. A header that the C grammar reads without a fault gives what
  it gave before. A valid C header is read as C++ too when only the C++ grammar can
  read it, because of its macros, or when it holds a class under
  `#ifdef __cplusplus`.
- A Unity `RUN_TEST` in `main` of a function that the file does not define, or
  defines more than once, gives an `unbound-registration` warning with its line and
  makes nothing a test (FR-051-AC-72). It made the whole file unreadable before, with
  all its other tests.
- Code that a literal `#if 0` disables, or that stands in the `#else` of a literal
  `#if 1`, gives no symbols, tests or claims in C and C++ (FR-051-AC-70). A test or
  an `implements` comment in such code counted before.
- A C or C++ macro call at file level that reads like a definition is no longer
  listed under a name inside it, and gives an `unnamed-declaration` warning:
  `DEFINE(*check_led)(int x) { }`, and in C `GUARD` without a semicolon before
  `foreach(x, xs) { }` or `if (x) { }` (FR-051-AC-67).
- A pure virtual destructor, `virtual ~Lamp() = 0;`, is a declaration. It is not
  listed, and an `implements` comment above it does not count (FR-051-AC-64).
- `X::operator int() const { }`, `operator int() { }` and `~X() { }` inside a
  function body give a `definition-in-body` warning. They were dropped without a
  word (FR-051-AC-67).
- `new struct lamp{1}` and the return type in `[]() -> struct lamp { }` are no
  containers (FR-051-AC-60).
- `int *TEST(S, C) { }` with the framework include gives an `uncounted-test` warning
  and is not listed as a function named `TEST` (FR-051-AC-69).

- A document that Quire could not read left the results without a word, in every
  release up to 0.73.1 (PLAT-2550, PLAT-2581). `quire coverage`, `matrix` and
  `relations` could then pass `--strict`, and a path query could say `complete`.
  This holds for a file that is not UTF-8 or cannot be opened, a directory that
  cannot be listed, a frontmatter block that is not a YAML mapping, is not closed,
  has lost its opening line or does not begin on the first line, a missing block, a
  symbolic link that is not followed, and a `type` in the wrong letter case. The
  coverage, relation and design matrix reports name each such document in
  `unread_documents` (FR-024-AC-13 to AC-17, FR-050-AC-80), `strict_decision` fails
  on it (FR-050-AC-81), and a path query is `partial` and names its path
  (FR-103-AC-11), as it does for a document with a relationship that cannot be read.
  `validate` warns about it, under `unreadable` or `unreadable-directory` where it
  said nothing before. A README and an index of loaded documents stay what they
  were. A strict run can fail now that passed before: read the documents it names.
- An edit by heading or block id in a document whose `---` block is not a YAML
  mapping changed another section and reported success, in every release up to
  0.73.1. It changes the named one (FR-022-AC-8).
- A source directory that cannot be listed gives an `unreadable-directory` error
  (FR-051-AC-80). It was left out without a word.
- A source file that could not be read or parsed stood only in the extraction
  diagnostics. The coverage, relation and design matrix reports name it in
  `unread_sources` (FR-050-AC-82, FR-084-AC-34, FR-092-AC-21), and
  `strict_decision` fails on it. A tree with a source file that is broken on
  purpose, such as a test fixture, needs a `source_exclude` for it.
- A document that git tracks was left out without a word when an ignore rule matched
  it or its extension was `.MD`. It is read (FR-024-AC-18, AC-20). A submodule below
  the document root that is not checked out is an unread directory (FR-024-AC-19),
  and so is every document that a sparse checkout leaves out (FR-024-AC-21).
- The assurance export left out unread source files, and unread documents when no
  module declares a required relation, without a word. It is refused and names them
  (FR-068-AC-10).
- The selected obligation inventory said `Complete` although it had passed over a
  document whose type differs from the archetype only in letter case (FR-053-AC-33).

### Added

- `SymbolExtraction::unread_sources` and `SymbolGraph::unread_sources`.
- `Spec::unread_documents`, in Python `Spec.unread_documents`, and
  `require_all_read` on the coverage, relation and design matrix reports.

### Changed

- `Diagnostic::DocumentWithoutFrontmatter` has a third field, `stated_ids`, and
  `malformed` is true too for a block that is not closed or does not begin on the
  first line. `StrictCause` has two new variants, `UnreadDocuments` and
  `UnreadSources`, `AssuranceError` one, `InputsUnread`, and `InventoryCauseDetail`
  one, `TypeCase`. `RelationReportMember` has a third field, `unread_sources`, and
  `SymbolDiagnostic` a fourth, `unread`.
- `make ci` runs the test suite with `c-symbols` and `cpp-symbols` too
  (`make test-c-family`).

### Known limits

- A macro in a parameter list, after a declarator (`int f(int) FORMAT(1, 2);`) or in a
  namespace head, and a macro call without a semicolon that no declaration follows,
  still make a C or C++ file unreadable, which is reported (FR-051-AC-73).
- A class behind a macro whose name is itself written in capitals, such as
  `class LAMP_API LED`, is listed only when the body declares its constructor or
  destructor, and is reported otherwise. A comment above `Q_OBJECT`, or above an
  export macro on a line of its own, claims nothing for the definition below it.
- An edit that makes a `.h` read as C++ instead of C, such as a class added to a C
  header, changes the language in the ids of all its symbols (FR-051-AC-57). A header
  in which C finds a Unity test stays C, and a class in it is reported and not listed.
- A Unity `main` in a `.h` that only the C++ grammar can read registers no test.
- A valid C header that the C grammar reads with a fault, and that holds `GUARD`
  before `foreach(x, xs) { }`, is read as C++ and lists `foreach` as a function.
- A class inside a function body of a `.h` that the C grammar otherwise follows is not
  listed, as before.
- `DEFINE(*check_led())(int x) { }` at file level reads the same as a function that
  returns a function pointer. It is listed as `check_led` and can take a claim or a
  test registration.
- `GUARD` without a semicolon before a macro call with a block at file level is still
  listed under the name of the call in C++, where parameters without names are
  ordinary, and in C when the call holds one name, as in `BOOL get(VOID) { }`.
- A definition in a `.c` or `.h` file reads the same as a guard macro before a macro
  call when it returns a bare type name by value and has two or more parameters that
  are all one bare name. It gives an `unnamed-declaration` warning and is not listed.
  That is `row_t get(row_t, col_t) { return 0; }`, which C23 allows and gcc accepted
  before, `inline Status on(Event, Context) { return Status(); }` in a C++ header
  named `.h` that the C grammar otherwise follows, and the old form
  `row_t get(a, b) { }` that declares no parameter. A name for one parameter avoids
  it. A function that returns a built-in type, `size_t` or a pointer is listed.
- Only the literals `0` and `1` are read as conditions. `#if (0)` and `#if FEATURE`
  leave both branches in place, and a disabled branch that holds text the grammar
  cannot read still makes the whole file unreadable, which is reported.

### Fixed: criteria and frontmatter values that were left out

- Quire read one table of a section and left the others out without a word, in every
  release up to 0.73.1 (PLAT-2873). `quire properties`, the grammar and quality checks
  and the assert facet took the first table after the heading. `coverage` and `matrix`
  did not see a table under a deeper heading. Every reader now takes every table of
  every section with the heading, in document order, also under a deeper heading
  (FR-010-AC-12): criteria (FR-047-AC-20, FR-052-AC-21), coverage and obligations
  (FR-049-AC-33), constraints and the other bound sections (FR-042-AC-11, FR-056-AC-14),
  the locators and asserts of modules (FR-011-AC-23, FR-033-AC-23), lint rules
  (FR-036-AC-8) and the glossary (FR-044-AC-9). A table in a fenced code block is an
  example and is not read.
- A criterion that Quire cannot read is named with its line instead of being passed
  over: `unread-criterion` for an id without criterion text (FR-047-AC-21),
  `id-outside-id-column` for an id in a table without the id column (FR-049-AC-34),
  `obligation-row-states-nothing` for a row without the statement column
  (FR-049-AC-35), and an `assert` error for a table that no locator reads
  (FR-033-AC-24). `strict_decision` fails on such a report with the cause `unread-rows`
  (FR-050-AC-84).
  An id in its short form (`AC-2`) or with a link around it is read as the id it is,
  and a row without outer pipes that stands in no table is named by the id in its
  first cell.
- `quire properties` gives the line of the row of each criterion. It could give an
  earlier line that holds the same text.
- A criterion row after the end of its table, as after a blank line, a sentence or a
  comment, is named with its line (`unread-criterion`, `id-outside-id-column`), and an
  id in emphasis or code marks without criterion text is named too (FR-047-AC-21,
  FR-049-AC-34).
- Of two equal frontmatter keys Quire kept the last value and said nothing, in every
  release up to 0.73.1 (PLAT-2901), so a second `relationships:` list hid the first.
  The document is still read with the last value, and each repeated key is named with
  both lines, at any depth: `repeated_keys` of the parsed document (FR-005-AC-9), an
  error of `validate` (FR-032-AC-14, FR-024-AC-22), a `repeated-frontmatter-key`
  diagnostic of `coverage` and `matrix` (FR-050-AC-83) and `repeated_keys` in the
  relation report (FR-084-AC-35). `strict_decision` fails with the cause
  `repeated-frontmatter-keys`, and a path query is `partial` (FR-103-AC-12). A module
  manifest, a clause set and a `## Layout` fence with a repeated key are refused
  (FR-013-AC-23, FR-081-AC-25).

**Coverage numbers can go down with this release**, because criteria are counted that
were left out before, and a strict run or a validation that passed can fail. The new
numbers are the right ones. Reports that an earlier release made for a document with
more than one table in a criteria section, or with a repeated key, can lack criteria:
make them again. `quire validate` and `quire coverage` name the affected files.

## [0.73.1] — 2026-12-22

### Fixed

- A C or C++ function is listed under its own name (FR-051-AC-66, PLAT-2522). A
  function that returns a pointer, a reference or a function pointer and has a
  named parameter was listed under the name of its last parameter, and a
  destructor under the name of its constructor. A destructor is now `~Name`, a
  conversion operator is `operator` with its type, a member operator is joined to
  its class with `.`, `namespace a::b` is `a.b`, a template specialisation has the
  template's name without its arguments, and a class, struct or namespace without
  a name is no longer listed under a name found inside it. The symbol ids of these
  declarations change with their names, and the false `symbol-id-collision`
  warnings they caused are gone.
- A header with the usual `extern "C"` guard, which opens and closes the brace in
  two separate `#ifdef __cplusplus` blocks, gives its declarations at their real
  lines, read as C and as C++ (FR-051-AC-68, PLAT-2522). It was reported as
  unreadable and gave none. Where a conditional splits a brace in any other way
  and that breaks the structure of the declarations, the file is still reported
  by file name and line, and so is a file with a declaration behind a macro the
  grammar cannot read, such as an export macro before the return type. A split
  inside a function body can do that too, or can leave the file readable.
- Nothing inside the body of a function or lambda is listed as a function or counts
  as a test, such as the macro call with a block in `TRACE(TLS) { }`; the methods of
  a local class are (FR-051-AC-67). See "What 0.73.0 got wrong" below.
- Only the definition of a class, struct, union, enum or namespace, the declaration
  with the body, is a container (FR-051-AC-60). Each mention (`struct lamp *p`)
  and each forward declaration was listed as one more container with the same id.
  Unions and enums are listed for the first time.
- A comment directly above a template, a `typedef` or variable that defines a
  struct, an `extern "C"` function or a friend function binds the definition in it
  (FR-051-AC-61).
  A comment that stands above no definition is still dropped without a report: one
  above a prototype, a forward declaration such as `struct lamp;` or an
  `extern "C" { }` block, and one with a blank line before the definition.
- The members of a CppUTest `TEST_GROUP` carry the name of the group, `Lamps.setup`,
  so two groups no longer give one id twice.

### Changed

- A C or C++ definition whose own name cannot be read gives an
  `unnamed-declaration` warning with its file and line and no symbol
  (FR-051-AC-67). That covers a name that a macro makes (`int PRIV(name)(int x)`),
  a macro call in the place of a definition (`DEFINE(name) { }`), and a class head
  that the grammar reads as a function (`struct EXPORT Lamp { int a; };`, or a C++
  class in a `.h`), whose members are not listed either. An enum behind an
  export macro (`enum class EXPORT Colour { red, green };`) is reported too. Text
  of the declaration stood in for the name before, or the body was left out
  without a word.
  Not reported and not listed: an exported C++ class whose body is empty or holds
  only macro names (`struct EXPORT Lamp { Q_OBJECT };`), and an exported plain enum
  with one entry. They read the same as a variable with an initialiser.
- Text inside a function body that has the shape of a function definition, such as a
  GNU nested function, gives a `definition-in-body` warning with its file and line
  and no symbol (FR-051-AC-67).
- A GoogleTest or CppUTest body that does not count as a test, for example because
  the file does not itself include the framework header, because the test stands
  inside an `#if`, or because a return type or a macro without a semicolon stands
  before it, gives an `uncounted-test` warning with its file, line and cause
  (FR-051-AC-69).
- The risk ratings of FR-100 to FR-103 (FRR-003, FRR-004) are now decided: by an
  AI agent, the program's coordinator, as delegate of the owner. No person has
  reviewed them, and the owner can change any of them. FR-101 and FR-102 are
  rated on their described behaviour only and are rated again when they are built.
  The 0.73.0 notes below call the ratings proposals; that was the state then. The
  records keep `status: proposed`, because `accepted` is for a person's signed
  acceptance.

### What 0.73.0 got wrong

These hold for a build with `c-symbols` or `cpp-symbols`. Check C and C++ results
of 0.73.0 again.

- A requirement could look covered although no test for it exists. In a C file with
  `unity.h`, a function that was only declared and registered with `RUN_TEST`
  counted as a test when a macro call with its name and a block stood in a function
  body, and a trace comment above that call backed the criterion.
- The same kind of macro call could take an `implements` claim, and beside the real
  test of that name it made the whole file unreadable.
- Functions were listed under the name of a parameter, a macro or a class, and
  structs were listed where they were only mentioned. Two declarations could share
  one id, a search by name could be ambiguous, and the count of production symbols
  was too high.
- An `implements` comment above a template, a `typedef struct`, a struct with a
  variable, an `extern "C"` function or a friend function was dropped without a
  word. So was one above a C function whose body holds text the grammar cannot
  read, and a GoogleTest or CppUTest body without its direct include.

### Missing from the 0.73.0 notes

- With `c-symbols` or `cpp-symbols` enabled, a C or C++ file in which the
  preprocessor splits a brace so that the structure of the declarations breaks is
  reported with `unresolvable declaration structure` and gives no symbols. Since
  this version the `extern "C"` guard is the exception.
- With those features enabled, C and C++ tests count as evidence symbols. On a
  tree whose specification declares trace rows and whose only tests are C or C++
  tests that bind no trace id, coverage now reports `hollow-denominator`, and
  `quire coverage --strict` fails on it.
- When a C function counts as a test: `RUN_TEST` names it directly in the body of
  `main` in the same file, between `UNITY_BEGIN()` and `UNITY_END()`, and the file
  itself includes `unity.h`. A runner in another file, or a `RUN_TEST` inside a
  helper or a nested block, does not count.
- When a C++ test macro counts as a test: the file itself includes
  `gtest/gtest.h` (`TEST`, `TEST_F`, `TEST_P`, `TYPED_TEST`, `TYPED_TEST_P`) or
  `CppUTest/TestHarness.h` (`TEST`, `IGNORE_TEST`). An include through another
  header, `gmock/gmock.h` included, does not count, and neither does a test inside
  an `#if` or `#ifdef`.

## [0.73.0] — 2026-12-22

### Added

- C and C++ symbol extraction, behind the opt-in `c-symbols` and `cpp-symbols`
  features; neither is a default (#856, SWM-981). C reads `.c` and `.h`; C++
  reads `.cc`, `.cpp`, `.cxx`, `.hh`, `.hpp` and `.hxx`. A trace marker form
  for either language must declare `syntax: comment`.
- A data-schema member can be marked `x-quire-property-field-reference`
  (#857). With `true`, a present value must be a string naming a row of the
  same record's `fields`; with `"list"`, that row must also hold a list. A
  failure is a `semantic.record-invalid` error, both in validation and in
  Filament extraction. A module without a `semantic` block has no record, so
  its values are not checked.

### Changed — can refuse input that loaded or ran before

- A build without `c-symbols` or `cpp-symbols`, the default build included, now
  records C or C++ as an unavailable language when the scanned tree holds such
  a file. Coverage, trace search, assurance export and the FR-045 symbol graph
  records (`symbols::trace::graph_records`) then refuse the tree with an error
  instead of ignoring the file. The symbol table still answers and lists the
  unavailable language. `.h` is read as C, so a C++ tree with `.h` headers needs
  `c-symbols` as well as `cpp-symbols`. Enable the matching features, or exclude
  the files from the scan (#856).
- A module that already used the name `x-quire-property-field-reference` can
  now fail to load. A mark that cannot be checked is refused: any value other
  than `true` or `"list"`, or a mark in a schema position the check does not
  read. A schema document that holds the name is also refused when it uses a
  reference or identifier construct the loader cannot follow (FR-069-AC-57).
  A document that loaded and validated before can now report a marked value
  that names no suitable row (#857).
- `SourceLanguage` has two new variants, `C` and `Cpp`, so an exhaustive
  `match` on it in Rust code no longer compiles without them (#856).

### Fixed

- `make ci` and `make validate` defects on main: the coverage payload test now
  carries `skipped_status_assessments`, and FR-100 has its `Dependencies`
  section (PLAT-2519).
- FR-100 to FR-103 have process-risk ratings that an agent proposed (FRR-003,
  FRR-004, `status: proposed`). No person has accepted them, although
  `make validate` counts them as ratings.

## [0.72.0] — 2026-12-21

### Added

- Versioned path queries enumerate bounded declaration witnesses across resolved
  corpus members and join exact-bound producer evidence (FR-103, PLAT-2445).
- Record identity is one rule, FR-100: a record's `id` is its local id, its
  address is `ix://<org>/<repo>/<id>`, and its type comes from `object` or
  `type`, never from the address. `quire validate` reports a document whose
  `id` is written as an `ix://` address (`bundle:id-is-address`), which no
  reference could reach, and names the local id to write instead. Warning in
  both postures unless configured.

## [0.71.0] — 2026-12-20

### Added

- Filament semantic extraction can validate mapped relationship rows using the
  verb registry, object roles, and allowed-link rules supplied in the snapshot
  (#849, PLAT-1400).

### Changed

- The code extraction adapters use `quire-code-parse` v0.4.0, so the workspace
  resolves a single `ix-trace-rs` v0.1.3 source (PLAT-2358).

## [0.70.0] — 2026-12-20

### Added

- The enterprise domain profile 2.0.0 is embedded beside 1.0.0, with the
  generic classification levels `public`, `internal`, `confidential` and
  `restricted` from core data. Modules can pin either version (#847,
  PLAT-2347).

### Changed

- `ix-trace-rs` is pinned to v0.1.3 (#846).

## [0.69.0] — 2026-12-16

### Added

- `traceability.vocabulary_coverage.enabled_when_any` activates a vocabulary
  check only when one of the listed document types exists, allowing ISO
  requirement checks to stay quiet in governance-only corpora (PLAT-2185).

## [0.68.1] — 2026-12-14

### Fixed

- Refresh the assurance export fixture for release attestation. The corpus
  retains the authored `satisfies` edge and harvests implicit `references`
  from the Markdown body (#838, FR-026, FR-072).

## [0.68.0] — 2026-12-14

### Added

- A `Fails:` line under an operation exposes the authored failure type and
  source span in semantic extraction. The lowering frontend resolves the type
  (PLAT-2280, FR-071).

## [0.67.1] — 2026-12-12

### Added

- Modules that opt in to `located-relationships` alongside `relationships`
  get format 2 declarations with a name, row span, and separate source and
  target multiplicities. The optional `Source Multiplicity` column defaults to
  `0..*`, and modules using the format 1 carrier retain their existing output
  (#824, FR-076).
- Format 2 aggregate roots derive read-only `members` from admitted composite
  relationship rows. The engine reports a disallowed member role on its row
  and directs authors of aggregate `Members` tables to `Relationships`.
  Population `Members` tables keep their existing behavior (#824, FR-081).

### Fixed

- Format 2 rejects both empty and populated `Relationships` tables at the
  header when the object has no table locator or schema projection for
  relationships or derived members (#826, FR-076).
- Hosted audit and mutation checks use the pinned lock and schema providers.
  Release checkout refusal tests work without relying on the source
  checkout's Git metadata (#830, #831, #832).

### Changed

- Sanitizer runs now require manual dispatch (#833, NFR-018).

## [0.67.0] — 2026-12-11

### Added

- `quire validate` reports a document whose `id` or `uuid` another document already declares (`bundle:duplicate-id`, `bundle:duplicate-uuid`), at warning in both postures (PLAT-2183, FR-038-AC-13).
- Lean 4 theorem links come from revision-matched `ix-trace-lean` exports.
  The source walk inventories Lean paths without parsing theorem commands
  or binding comments. Imported declarations retain their structured names
  and may have no source line (FR-051, FR-062, FR-094).

## [0.66.1] — 2026-12-11

### Fixed

- In a multi-member `validate --okf --strict --repo` run, an `ix://<org>/<repo>/<id>` target in a `## Relationships` row or record reference cell that names another loaded member resolves against that member's artifacts with no module `imports` entry, and is checked against the verb's `allowed_links`; an id the member does not hold is refused (FR-085-AC-26..28, PLAT-2199).
- `traceability.acyclic_edges` reads `## Relationships` rows as well as frontmatter edges, so a loop of typed parent rows (for example `parent_unit` between units) is reported as `cyclic-<verb>`, inside one repository or through two members (FR-058-AC-53, PLAT-2184).
- An empty `vocabulary_coverage` projection honours the bundle's
  justified-absence records: the single finding counts only unanswered
  values, and none is reported when every value is answered
  (FR-059-AC-11, PLAT-2185).
- Repository-qualified QSL `formalizes` markers resolve criteria minted by
  the named corpus member (FR-094-AC-12).

## [0.66.0] — 2026-12-11

### Added

- Lean theorem extraction and criterion trace binding (#820).

### Fixed

- `make lint` (`-D warnings`) no longer fails on an unused `std::process::Command` import in the `corpus::spec` tests on non-Linux hosts; the import is now gated like the Linux-only test that uses it.

## [0.65.0] — 2026-12-04

### Breaking

- The checked semantic clause language is `filament`, not `quire` (#814): a
  fenced clause with the `quire` language is no longer the checked language, and
  the `language` pattern in `schemas/output/semantic-v1.schema.json` accepts
  `filament` instead of `quire`. The `agent-ix-semantic-schema` dependency moves
  to rev `850129fa` (FR-071, FR-081).
- Impact findings `unresolved_id`, `unavailable_specification` and
  `non_binding_marker` carry the changed `symbol` and its `side` (`base` or
  `head`), and each dependency-move `selected_tests[]` row carries the test
  runner `filter` (#816, FR-099-AC-7, FR-099-AC-10). The `ImpactFinding`
  variants and the `DependencyTestReason` struct gain fields, so code that
  matches the variants without `..` or builds the struct with a literal must be
  updated.

### Added

- Union record keys (FR-081-AC-23) and a `to_where` target selector on required
  relations, with the rejected counterparts reported in the relation report
  (FR-058-AC-49, FR-058-AC-50, FR-084) (#815). The public `RequiredRelation`
  gains a `to_selector` field.

## [0.64.1] — 2026-11-29

### Fixed

- A schema holding a number outside the finite `f64` range (`999e999`) no
  longer panics the validator (NFR-011). A schema with such a number anywhere in
  it, or in a document its `$ref` reaches, is refused with the number and its
  JSON pointer. `validate`, `validate_all` and `apply_patch` report a value
  holding one as a schema violation.

## [0.64.0] — 2026-11-29

### Added

- A `key_product` locator assert: a table's rows cover each combination of
  values listed by other tables in the document exactly once, and further
  columns name only listed values (FR-033-AC-19..22).
- Waivers on the retained-evidence path (FR-078-AC-8): `CauseCode::Waived`
  (`waived`), `UnbackedRow::waived` and the `retained_evidence` example.

### Changed

- **Breaking:** `evidence::strict_decision` takes a `WaiverPolicy`
  (`Reject` or `Accept`) as its third argument.
- A record claim whose target also has a non-passing result other than
  `waived` is refused as `record-conflict` at any record locator, not only at
  its own.
- A declared evidence target backs a reference row only when its declaration
  reads the column that gives the row its id.

### Fixed

- Python `check_grammar` and `classify_properties` raise `QuireSchemaError`
  when no module loads from a given `module_root`, instead of returning results
  computed with the default vocabularies (FR-028-AC-11).
- A constraint or metric row whose method cell is a retirement value
  (`Withdrawn`) is retired like an acceptance-criterion row (FR-050-AC-75).

### Removed

- The whole-report coverage snapshot, its test and the
  `coverage-baseline-update` make target (FR-050-AC-20 withdrawn).
- Requirement rows that cannot be verified in this repository (#809):
  - NFR-017 (loom concurrency permutation) and its pattern-only loom test.
    The loom model of the lazy body cache stays, untagged, on the scheduled
    `make loom` lane; FR-025-AC-8 is backed by the TSAN race test.
  - WASM binding claims: FR-046-CON-2, FR-046-CON-3, FR-046-AC-2,
    NFR-020-AC-3 and the Python/WASM divergence metric. FR-046-AC-1,
    FR-072-AC-6 and NFR-021-AC-4 now cover the Python binding only, and
    FR-046-AC-4 is checked by `make check-wasm`.
  - The one-time YAML engine differential rows NFR-009-AC-6 and
    NFR-009-AC-7, and NFR-021's checked-in output-baseline metric.

## [0.63.5] — 2026-11-27

### Fixed

- Release evidence refuses a dirty checkout before running packaging preflight
  checks, while retaining preflight validation before costly suite execution.

## [0.63.4] — 2026-11-27

### Fixed

- Release evidence packaging and verification accept wrapped whitespace in the
  declared suite contract while retaining required passing evidence checks.

## [0.63.3] — 2026-11-26

### Added

- Design-matrix coverage can retain valid rows while reporting dropped required
  relations.
- Value streams extract ordered, typed stages with stage-owned outcomes and
  capability and process bindings resolved to semantic identities.
- QSL source extraction recognizes `.qsl` files alongside `.native` files.
- Python property classification records include the `obligation` field,
  matching Rust classifier results.

### Fixed

- Multi-repository validation resolves typed record-table relationships under
  the source member's package identity.
- Table validation checks the locator that supplied fallback rows, and composed
  corpora retain artifact kinds for typed references across repository boundaries.
- Semantic clause spans retain explicitly supplied repository identities, and
  unit names resolve only through declared imports.
- Release evidence collection distinguishes stacked trace attributes from
  distinct source definitions using compiler-proven record owners.

## [0.63.2] — 2026-11-26

### Added

- **Typed references in record table rows (FR-081-AC-22).** Object-array
  record tables now emit typed row relations from module-declared `SemanticId`
  columns admitted by `allowed_links`, with validation paths to the source cells.

### Changed

- **Breaking, PLAT-1449 (FR-050-AC-70):** `TraceTargetSource::FrontmatterId` and the
  `from: frontmatter_id` manifest source let a target mint typed artifact ids without
  a section. `TraceTarget.section` is now optional to represent this source; Rust
  callers that read it must handle the absent section. Existing section-based
  targets retain their behavior.
- **Breaking, PLAT-1873:** `semantic::BundleArtifact` and
  `semantic::ImportedArtifact` gain optional `source_span` fields (JSON
  `sourceSpan`) so callers can provide declaration locations for typed
  cross-module references. Existing Rust struct literals must initialize the
  new fields. The crate version advances from `0.62.3` to `0.63.0` under the
  pre-1.0 breaking-change policy.
- **Breaking, PLAT-1804:** a traceability declaration that cannot load now drops itself instead
  of failing its module or emptying the merged model. `TraceabilityModel::validate` returns the
  failing declarations (`Vec<DeclarationFailure>`) and `prune` removes them; `ArchetypeLoadFailure`
  gains `declaration` (kind and item). `validate_bundle` and `validate_corpus` report each drop as
  the non-registrable `trace:declared-model-dropped` error. A key the engine does not know under
  `traceability:` still fails the load loud.
  `Registry::require_complete_model` is the one guard: `coverage::compute`,
  `corpus::{relation_report, design_join, design_matrix}`, `obligation::inventory` and
  `symbols::trace_search::search` refuse with `DroppedDeclarations` (typed module, kind, item)
  rather than compute over a model with dropped declarations. `search` now returns `SearchError`.
  Upgrade notes for consumers: quire-cli's `require_traceability_model` runs before `compute`
  and must check `registry.dropped_declarations()` first, also in `trace`, so every drop is
  named and gets the distinct FR-050 exit; quoin's `coverage_error` match over `CoverageError`
  is exhaustive and needs a `DeclarationsDropped` arm on the bump.

### Added

- **Breaking, PLAT-1831:** `ExpectedOutput` gains an optional `producers` list (validated at load:
  non-empty, unique, trimmed kinds), and `ClauseSetDiff` gains an `output_catalog` member
  (`OutputCatalogDiff`) that `clause-diff-v1` now requires as `outputCatalog`.

- QSL-2517 (NFR-140): `traceability.trace_id_qualifiers` declares tag prefixes (`FSpec-` for
  `agent-ix/filament-specification`). A `verifies` tag written with a declared prefix or as
  `ix://<org>/<repo>/<id>` binds the criterion of that corpus member only; an unresolvable tag
  binds nothing and is reported as `unresolved-qualified-trace-id` (repository outside the corpus,
  or id the member does not mint).

## [0.63.1] — 2026-11-25

### Fixed

- Preserve scalar `owner` metadata when extracting typed declarations, and resolve imported relationship targets against their declared sources.

## [0.62.0] — 2026-11-16

### Added

- **Breaking, PLAT-1479 (#694):** flow denials now expose remediation names,
  descriptions and declared changes (`adds`, `sets` or `removes`) as structured
  details. `FlowDenial.remediations` changes from `Vec<String>` to
  `Vec<FlowDenialRemediation>`, and denial messages include those details.

## [0.61.0] — 2026-11-15

### Added

- **Breaking, PLAT-1441 (FR-069, FR-081, FR-084, #690):** frontmatter-owned
  record keys. A `required_relations` entry accepts an optional `record_keys`
  allow-list, and the FR-084 relation report carries the selected record of each
  document, filtered to those keys. The record's archetype is selected by
  `type`, not `object`. A document whose relationships are unreadable withholds
  the flattened typed relation keys. `RequiredRelation` gains `record_keys`,
  `RowDocument` gains `record`, and `KeyOwner` gains a `Frontmatter` variant, so
  struct literals and exhaustive matches of these types need the new members.
- **Breaking, VER-75 (FR-094, #689):** the `formalizes` relation from a
  requirement to a formal rule, with a QSL symbol adapter. Unknown `formalizes`
  ids resolve out of relations and report by reason. `SymbolRecord`,
  `SymbolGraph`, `SearchResult` and `TraceTagGrammar` gain `formalizes` fields
  (`SymbolGraph` also `formalizes_unknown`, `formalizes_resolved` and
  `formalizes_findings`), `SourceFile` gains `unbalanced_braces`, and
  `SymbolKind` gains `Declaration`, `SourceLanguage` gains `Qsl`, so struct literals and exhaustive matches
  of these types need the new members.
- **Breaking, PLAT-1692 (FR-050-AC-68, #680):** `coverage_matrix` criteria carry
  `unbacked_claims`, diagnostic-only occurrences naming the criterion that do
  not back it (`tagged-without-citing-matrix-row`, `unmarked-trace-id`).
  `CoverageMatrixCriterion` gains `unbacked_claims`, so struct literals of it
  need the new field. `coverage-v1.schema.json` adds `unbacked_claims` and
  `CoverageMatrixUnbackedClaim`.
- Composed semantic records are validated against the archetype's data schema
  (#681).

### Fixed

- Bash here-string no longer raises a parse diagnostic during shell symbol
  extraction (#686).

### Changed

- PLAT-1697 (#685): spec documentation only; the validation corpus is aligned
  with the archetypes. No validation behavior changes.
- **Breaking, PLAT-1689:** `edges:disallowed-edge-target` checks resolved,
  frontmatter-authored relationships against the target document's registered
  archetype and, when resolvable, its `object:` type and roles. Synthesized
  `references` links without authored relationship provenance remain navigation
  edges and are not kind-checked. A same-key deduplicated edge with authored
  relationship provenance is checked once. A
  mismatch is an error under `Strict` and a warning under `Okf` (previously a
  warning in both), with both levels still overridable through
  `grammar_severity` / `--severity`. Findings use the source file path and name
  both source and target file paths. A `Strict` bundle with an existing
  wrong-kind authored relationship now fails validation.

## [0.60.0] — 2026-11-13

### Added

- PLAT-1597 (FR-053-AC-24..31): an obligation source may declare
  `criticality_field`, the frontmatter key of the stating document whose string
  value rates every obligation derived from it, so a rating authored once on a
  requirement reaches each criterion (`quire coverage --json` `obligations[].criticality`;
  the published schema already carries the key). A non-empty `criticality_column`
  cell wins for its own row; a null, blank or non-string value is no rating;
  nothing is defaulted or inferred. A combinatorial source's obligation carries
  the rating too, and a blank `criticality_field` fails module load. **Breaking:** `ObligationSource` gains
  `criticality_field`, so struct literals of it need the new field. Sources
  declaring none are unchanged.
- PLAT-1674 (FR-058, #667): `required_relations` entries accept an optional
  `when_any` list of `{verb, direction: outgoing|incoming, other: [kinds]}`
  conditions. A `from` document is in scope when any one condition holds over a
  resolved edge; documents out of scope yield no finding. It composes with
  `where` and `exclude` by intersection. A malformed `when_any` fails at load
  naming the relation, and an `other` kind nothing declares reports under
  `trace:undeclared-relation-vocabulary`. A manifest declaring `when_any` was
  refused at load with `unknown field when_any` before this release.
- PLAT-1587 (FR-092): `design_matrix`. Runs the FR-086 join once over the
  per-member `coverage_matrix` the caller supplies and returns the matrix with a
  `design` array on each requirement entry that a design relation obliges: one
  block per relation in `design_relations` order (`relation`, `check`, `state`,
  `elements`, `dangling`, `kind_mismatch`), each element carrying its archetype
  as `kind`. Entries gain `repo` and `id`, each criterion gains `design_elements`,
  a requirement with no criteria that a relation obliges gets an entry with
  `criteria: []`, and a requirement no relation obliges has no `design` key.
  Entries are ordered by `repo` then `document`. Without `design_relations` and
  without a member identity the output is byte-identical to `coverage_matrix`;
  the `coverage` report is unchanged. An entry naming no declared relation fails
  with `RelationReportError::UnknownDesignRelation`. An entry carries `carried`
  (FR-090) as the matrix entry states it, or, for a requirement with no criteria,
  as its document states it.
- **Breaking, PLAT-1578:** `CoverageMatrixRequirement` gains `carried:
  Option<serde_json::Map<..>>`, `CoverageReport` gains `carried_vocabulary:
  BTreeMap<String, Vec<String>>`, and `TraceabilityModel` gains `carried_fields`,
  `field_consistency`, `required_fields` and `vocabulary`, so struct literals of
  these types need the new fields. `coverage-v1.schema.json` adds the optional
  `carried` and `carried_vocabulary` keys and no other.
- PLAT-1578 (FR-090, FR-091): ordered-field consistency, declared as module
  data. `traceability.carried_fields` carries a frontmatter value as written onto
  a `coverage_matrix` requirement entry under `carried`, and reports the `enum`
  of its key once per run as `carried_vocabulary`; archetypes whose enums differ
  report `trace:carried-vocabulary-mismatch`, and one name read from two keys
  fails the merge naming both modules. `field_consistency` (with an optional
  `via` hop) reports `trace:<check>` when a document states a value ranked below
  the document its edges reach, ranked by an `enum` in a frontmatter schema, and
  `trace:undeclared-field-value` for a value outside that `enum`.
  `required_fields` reports a document that states no value, and `vocabulary`
  holds a stated value to a carried field's vocabulary. A declaration naming an
  archetype, field or carried name the merged registry lacks reports
  `trace:undeclared-relation-vocabulary`. The engine holds no archetype, field,
  verb, rank or value, and never assigns, fills in or writes one.
- **Breaking, PLAT-1418:** `LinkedEntry::Resolved` gains `realized_criteria:
  Option<Vec<String>>` (`Some` only in `design_join`), so downstream pattern
  matches need `..`. FR-084 behaviour changes with FR-058 CR-416/417: an edge
  authored with the counterpart label of a listed verb now satisfies a relation
  and appears in `linked`, an `incoming` row now lists `dangling` entries for an
  inverse-authored edge to an absent document, and a criterion edge is read as
  an edge to its owning document.
- PLAT-1418 (FR-086, FR-058 CR-416/417, FR-038 CR-418): the design-element join.
  A module's `traceability.design_relations` names `required_relations`
  entries, and `design_join` returns the FR-084 report for those relations in
  that order, one row per obliged document, an `uncovered` row when nothing
  realizes it, and `realized_criteria` on each resolved `linked` entry. Relation
  matching now reads an edge authored with the counterpart label of a listed
  verb from the opposite end (through the registry inverse index, a pair
  counted once), and reads a dangling edge to a criterion id minted by one
  document of the target member (a trace target named by an `obligations:`
  source) as an edge to that document; such an edge draws no
  `dangling-reference`. A blank or repeated `design_relations` entry fails
  module load, and an entry naming no declared relation reports under
  `trace:undeclared-relation-vocabulary` and fails the join.
- PLAT-1682 (FR-010 CR-008): `DiagramBlock::line`, the 1-based line of a fenced
  block's opening fence (full-file coordinates, frontmatter counted, for
  `extract_diagrams`; slice-relative for `diagrams_from_content`).
- PLAT-1554 (FR-084): the two-way relation coverage report. `relation_report`
  produces, for every declared `required_relations` entry, one row per obliged
  document with its `state` (FR-058 satisfaction), the documents linked to it,
  dangling and kind-mismatch edges, and verification read from the FR-050
  `coverage_matrix`. The engine holds no archetype, verb or field name of any
  chain. `required_relations` selection and satisfaction are now shared by the
  finding check and the report.
- PLAT-1556 (FR-085): a corpus of several repositories. `Spec::from_members`
  takes `CorpusMember`s with a caller-declared `<org>/<repo>` identity;
  `ix://<org>/<repo>/...` edges resolve into the member declaring that identity
  (ASCII case folded), `Spec::by_qualified_id` addresses `(identity, id)`, and
  `validate_corpus` validates each member against the shared corpus. Findings
  carry a `repo` field, a relation edge to a resolved target outside its `to`
  is reported as `trace:target-kind-mismatch`, and a relation finding names each
  dangling reference as authored. `Edge` gains `source_repo`, `target_repo` and
  `references`. `Spec::member_count` and `Spec::member_identity` describe the
  members; `CorpusError` names every refusal.

### Changed

- PLAT-1500 (CR-419, FR-049-AC-26, AC-28..31): trace-target minting, obligation
  sources and the FR-050 rollup read every table under a declared section
  outside fenced code blocks, as the document-reference scan does. An id that
  appears only in a later table is minted and a later table's row is a rollup
  row. The id-column, status-column and inventory column findings are per
  section, and a combinatorial source builds its space from every table.
- **Breaking, PLAT-1682:** `DiagramBlock` is now `#[non_exhaustive]` (it gains
  fields without a further break), so it can no longer be built with a struct
  literal outside the crate. Fence recognition follows CommonMark, measured from
  the enclosing list item's content column, in the heading walk, `extract_diagrams`,
  the `code_block` locator, list-item minting and table detection: a closing
  fence must be at least as long as the opener and carry no info string, a fence
  indented four columns past its container is not a fence, a backtick opening
  line whose info string has a backtick is not a fence; a fence left open in a
  list item ends with the item. `DiagramBlock::index`
  documented as the ordinal among the returned (filtered) blocks.

- **Breaking, PLAT-1556:** `Spec::with_bundle_package` now returns
  `Result<Spec, CorpusError>` and re-resolves under the declared identity, so
  an `ix://` target naming another repository stays dangling even when the local
  corpus holds the id, and stops satisfying a relation with a constrained `to`.
  It is an error on a corpus of several members.
- **Breaking, PLAT-1556:** `Edge` is `#[non_exhaustive]` and its equality ignores
  corpus-internal slots; it can no longer be constructed outside the crate.
- **Breaking, PLAT-1556:** over a corpus of several members `by_id`, `outgoing`
  and `referencing` answer nothing for an id more than one member holds; use
  `by_qualified_id`. `build_assurance_export` refuses such a corpus with
  `AssuranceError::MultiMemberCorpus`, and `BundleFinding` gains a `repo` field.

### Removed

- **Breaking, PLAT-1501:** the public `audit_table::audit_spec_dir` is removed; it
  only read this repository's own `spec/tests.md`, which is deleted in favour of
  the computed matrix (`quire matrix`). `audit_table::audit_gaps` is unchanged,
  and `make validate` no longer runs an audit-table stage.

## [0.59.1] — 2026-11-12

### Fixed

- PLAT-1484: a manifest archetype `record_validation: null` is refused at load
  (`semantic.invalid-value`, naming the archetype) instead of read as absent
  (FR-069-AC-29). `data_schema`, `body_extraction`, `frontmatter_schema_ref`
  and a top-level `semantic` authored as `null` are refused the same way
  (FR-069-AC-30/31).
- PLAT-1491: a document-reference declaration reads every table under its
  declared section, not only the first, so findings for later tables are no
  longer silently dropped; tables inside fenced code blocks are not read
  (FR-049-AC-23..25, AC-27).

## [0.59.0] — 2026-11-12

### Added

- PLAT-1420/PLAT-1485: `TextRights::Licensed` (`licensed` on the wire) permits
  clause text without a `clearance_ref`; `check_publishable(&LoadedModule)`
  returns the `RestrictedClauseSet` list (authority, id, version, text-clause
  count, never clause text) of licensed sets; a manifest `clause_sets` that is
  not a list of strings fails load naming the key (FR-083, FR-073).

### Changed

- PLAT-1420: `Manifest::clause_sets` is now `Vec<String>` instead of
  `Vec<PathBuf>`, so non-string entries are rejected.

## [0.58.0] — 2026-11-12

### Added

- **Located engine findings, PLAT-1478:** every locator exposes the 1-based line
  of each value it located (`extract::locator::eval_located`, FR-033-AC-18);
  `BundleFinding.line` carries the referencing row's line for
  `dangling-trace-reference` and `reference-kind-mismatch`, and the line of a
  bridged document-level error or warning (FR-049-AC-19..22); an archetype of a
  `semantic` module may declare `record_validation: { schema, locate_absence_at }`
  to validate the FR-011 yield record, one located `semantic.record-invalid`
  finding per validator error (FR-069-AC-21..28).
- **`where` selector on `required_relations`, PLAT-1477 (FR-058-AC-12..22):** a
  relation can narrow its obligation to `from` documents whose frontmatter
  `field` holds one of `values` (trim + ASCII case fold); a malformed `where`
  fails module load, and one that selects nothing reports under
  `trace:undeclared-relation-vocabulary`.

### Fixed

- Every FR-058 finding (required-relation, cyclic `acyclic_edges` and
  `undeclared-relation-vocabulary`) is advisory under `Strict` as well as `Okf`
  (FR-058-AC-7); they were hard errors under `Strict`.

## [0.57.0] — 2026-11-12

### Added

- **Kind-typed cell references, PLAT-1472 (#650, spec #649):** a declared table
  column of references can carry a kind column; a referenced id whose artifact
  kind differs from the declared kind yields a `reference-kind-mismatch` finding
  (FR-049-AC-10..18).
- **Requirement criticality in the coverage matrix, PLAT-1413 (#648, FR-082):**
  each `coverage_matrix` `requirements[]` entry carries the requirement's
  frontmatter `criticality` verbatim when present.

### Fixed

- PLAT-1408 (#647): a `dangling-reference` bundle finding is located at the source document's loaded path instead of its artifact id (FR-038-AC-11).

## [0.56.1] — 2026-11-11

### Fixed

- PLAT-1392 (#642): criterion tags bind again in a repository that declares no
  test-matrix rows. Row binding (PLAT-2, #587, since 0.54.0) constrained every
  criterion even when no TestMatrix existed, so a repository with a computed
  matrix rejected every criterion tag as `criterion-tagged-outside-row`. A
  declaration now constrains only when the repository declares test-matrix rows
  for it; inspection rows widen the allowed rows but never constrain
  (CR-411, FR-050-AC-67). The rule is unchanged where a matrix exists.
- **Symbol ids, PLAT-1393 (#643):** a method in a Rust trait impl gets a
  trait-qualified id, `<Type as Trait>::method` (trait as written, whitespace
  normalised), so several `impl From<X> for T` no longer collide on `T::from`.
  Inherent-impl methods keep `Type::method`; the `contains` edge still starts
  at the impl target type (CR-410, FR-051-AC-31/32).

## [0.56.0] — 2026-11-10

### Changed

- **Breaking, PLAT-1369 (#636):** the `semantic_core` instance strip is removed
  from the semantic block loader. A module manifest whose `semantic` block still
  carries a `semantic_core` key is now refused; remove
  the key. The block validates against the embedded module-manifest schema as-is.
- PLAT-1386 (#639, #640): strict coverage exempts unbacked rows whose status is
  planned, blocked or parked (FR-050-AC-64..66). Adds `totals.strict_exempt_unbacked`
  and per-record `strict_exempt: true` (both omitted when absent),
  `CoverageReport::{strict_exempt_unbacked, non_exempt_unbacked}`, and
  `strict_decision` ignores exempt rows.
- PLAT-1377 (#633): relocks `agent-ix-semantic-schema` (filament-core-data
  semantic-core 0.4.0) and repoints the fixture, test and output-schema `$ref`s
  from `semantic-core/0.3.3/` to `semantic-core/0.4.0/`. There is no
  `{kind, value}` wire change in quire-rs. The relock brings the FCD contract
  changes: the manifest `semantic` block drops `semantic_core`, `PACKAGE_LOCK`
  leaves `SCHEMAS`, and the manifest gains the FR-149 keys.

### Added

- PLAT-212 (FR-069, #637, #638): the semantic block accepts `import_types`, a
  map from each declared import package to the type names the module uses from
  it. Malformed values are refused as `semantic.invalid-value`. A `$ref` under a
  declared import's schema base is admitted as an opaque subschema without
  fetching, import-type diagnostics are reported across loaded modules, and a
  refused package cycle is named at the type level.
- PLAT-866 (#635): the corpus harness loads the ecosystem from provider checkouts.
- PLAT-362 (#634): trace marker on the shared-mutable audit script.

## [0.55.0] — 2026-11-09

### Changed

- **Breaking, PLAT-847 (CR-215, #627):** only explicit marker forms bind a
  `verifies` relation: `#[trace]`, `@pytest.mark.trace`, `trace(...)` and
  `#[implements]`. The legacy textual trace forms (comment, docstring and
  test-name ids) no longer bind, so a repository not yet retagged reports lower
  coverage. A module that declares `trace_tags.legacy` is now refused at load
  with `unknown field legacy`; the `marker-form-mismatch` and
  `tag-on-non-binding-symbol` diagnostics are gone, replaced by the advisory
  `trace-id-outside-marker` (see Added and Removed).
- **Breaking, PLAT-866 (FR-062, #628, #630):** a Python or TypeScript
  `implements` relation is written as a structural form, `@implements("FR-1")`
  or `@implementing(...)`, instead of a comment. The spec-artifacts-process
  module replaces its Python and TypeScript textual forms with no coexistence
  window, so a comment form then binds nothing and is reported by the
  `trace-id-outside-marker` advisory, whose replacement text now names the
  structural form of the symbol's language and position (kind alone for a
  TypeScript `function` declaration).
- **Breaking, PLAT-277 (F4):** documents that validated before are now refused as unknown types. An `archetypes:` entry that declares no quire-owned key (no validation part, FR-031 carry-over key or retired field) is a Filament presentation row and is no longer registered as an accept-anything type. Real affected documents are `type:` rows with no validation part, such as `type: Spec` in quire-wasm/spec/spec.md and filament-view-standard/spec/spec.md, `Test Matrix`, `Application Spec` and the engineering-assurance display names; the real types are the CamelCase names in `artifact_types`. A name in both `archetypes:` and `artifact_types:` of one module is now one registry entry and no longer reports `DuplicateArchetype`; a name from two different modules still does (FR-013-AC-20, FR-013-AC-21).
- **Breaking, PLAT-214 (quoin#338):** a module set that loaded before is now refused: two loaded modules that export one semantic type
  name no longer resolve by load order. The later sorted root is refused with
  `semantic.duplicate-export` naming the type and both modules (FR-069-AC-15).

### Added

- `trace-id-outside-marker`: one warning per id-shaped token in a comment or
  docstring attached to a declaration in Rust, Python or TypeScript, naming the
  file, line, qualified symbol, the id and the text to write instead, rendered
  from the module's declared marker `template`
  (`SymbolGraph.outside_marker`; PLAT-847, FR-051-AC-22, AC-24, AC-49, AC-50).
  String contents are masked in every language; a Python docstring is the
  annotation channel there.
- Record-sections extraction (PLAT-1370, FR-081, quoin FR-121/FR-122/FR-123):
  when `semantic.mappings` names `record-sections`, a `##` section whose heading
  matches a record key of the object type's `data_schema` (ignoring case, space,
  hyphen and underscore) extracts to the new `record`, with a span per key in
  `recordSources` and a state per key in `availability.recordKeys`. A table, a
  bullet list or one inline value is read by the key's schema type; the single
  `## Provider`/`## Exposes` id, the architecture forms (`routes`,
  `associated_types`, the `## Layout` fence to `records` and `endianness` with
  `size-unknown-field` and `size-ambiguous`, `thresholds` with
  `status-required`) and the copy of `values`, `states`, `transitions` and
  `steps`, `members` (as `RelationDecl[]` with the composite verb: `member-verb`,
  `declared-in-members`) and `vocabulary` to their record keys follow quoin
  FR-122 and FR-123. A property no mapping can read is refused as
  `schema-unreadable`, never silently prose. **Additive for
  `semantic-v1`:** the three keys are new and absent unless the token is named,
  so every existing record is unchanged (FR-076-AC-9). **Breaking for Rust
  struct-literal construction:** `TermDecl.doc` is now `Option<String>` (an empty
  `Description` is omitted, not `""`), and `Availability`, `SemanticExtraction`,
  `DeclarationRecord` and `CompiledArchetype` gain fields.
  `SemanticContext::with_record_schema` supplies the schema; the Python entry
  takes `schemaDocuments`. Golden cases: `quire-fixtures`
  `fixtures/record-sections`. `record_key_owners` backs the FR-122-AC-7
  ownership audit.
- Shell source symbols: a `.sh` file mints a `function` per definition and one
  `entry_point` spanning the file, parsed with `tree-sitter-bash` under the new
  `shell-symbols` feature (default on). A `language: shell`, `syntax: comment`
  `markers` form reads `#` comment nodes; its `entry_paths` globs gate which
  entry points bind, and a marker that binds nothing is reported as
  `outside-entry-paths`, `function-not-evidence` or `not-in-tag-channel`
  (PLAT-362, FR-051-AC-34..46, CR-213).
- Structural `implements` syntax (PLAT-866, FR-062-AC-18..27, FR-051-AC-51,
  #628, #630): `trace_tags.implements` `syntax` takes `python_decorator`,
  `typescript_decorator` and `typescript_wrapper`. The adapters match exact
  decorator node text and wrapper-chain callee calls, with no import
  resolution. A TypeScript `const`/`let`/`var` declarator initialised by a
  wrapper chain mints a `Function` symbol, and both links of a nested chain bind
  to it. An unknown value, a wrong-language form or use under `markers` is
  refused at load naming the form. New warnings `implements-syntax-unattached`
  and `partial-implements-syntax-match`.

### Removed

- Only a marker form binds a `verifies` relation (PLAT-847, FR-051-CON-3,
  FR-051-AC-11, CR-215). The textual trace forms are gone: a model's
  `trace_tags.legacy` list (a module that still declares it now fails to load),
  `TraceLegacyForm`, `id_format` reconstruction from captures, `rewrite_to` and
  `RewriteSuggestion`, `SymbolGraph.rewrites`, `TraceProvenance` and the
  `provenance` field of `VerifiesRelation` and of the assurance export's
  `verifies` relation, `SymbolGraph.non_binding_tags` and the
  `tag-on-non-binding-symbol` reason, and the census fields and diagnostic for a
  test's own name (`self_named*`, `marker-form-mismatch`, FR-050-AC-44). Coverage
  falls for a repository not yet retagged: the evidence standard changed, not the
  tests.

## [0.54.0] — 2026-11-08

### Changed

- **Breaking (Rust API), PLAT-874 (#596):** coverage, trace, search, export and
  graph entry points return `Result`: a build that cannot extract a requested
  language is refused with `ExtractionUnavailable` instead of reporting an empty
  measurement (`SymbolExtraction::require_available`).
- **Breaking (crate rename), PLAT-876 (#605):** the workspace crate
  `quire-rust-extraction` is now `quire-code-extraction`; the `rust-symbols`,
  `python-symbols` and `typescript-symbols` features are unchanged.
- **Breaking, PLAT-35/PLAT-55 (#593):** transition `Emits` and step
  `Consumes`/`Emits` cells resolve through the bundle index (by id or declared
  name) to `SemanticId`s, and relationship rows whose verb is a typed relation
  key of the object type's data schema lower into that `SemanticId[]` key.
  Unknown, unadmitted, ambiguous, repeated and empty items are refused; a typed
  key in frontmatter is `semantic.duplicate-authority`, and a rejected verb on a
  typed-only type is `verb-not-typed-key`. Without a bundle index or package the
  rows advise and the model is unavailable, with no error.
- **Breaking, FR-075, PLAT-8 (#591):** a population has one `extent`, `closed`
  or `open`, read from frontmatter; the retired `Type | Extent` table is refused
  under any manifest.
- Module-path environment roots are unioned with the default module root, and
  every unreadable manifest is a hard load failure; unknown top-level manifest
  keys are denied (PLAT-106, PLAT-323, #589).
- Criterion tags bind to their declared matrix rows; a tag with no declared row
  is rejected (#587).
- `ix-trace-rs` is pinned by rev, like the other consumers (PLAT-116, #584).

### Fixed

- A `columns` assert also checks each row's cell count (reason `row-width`,
  FR-033-AC-17), and bundle validation no longer reports `ix://` targets under
  a foreign org/repo authority as `dangling-reference` (PLAT-217, PLAT-1056,
  #590).
- Bundle validation folds ASCII case when comparing an `ix://` authority to the
  declared package (PLAT-1357, FR-038-AC-10, #621).
- Skeptic-oracle detection scans assertions once per binding name, so it is
  linear instead of quadratic (PLAT-182, #608).
- Extraction warns on the legacy `Implements:` doc-comment form, one finding
  per authored line at the innermost owner (PLAT-1170, FR-050-AC-61/62, #615).
- Semantic fixture mappings state entry-error reasons by locus (PLAT-58,
  FR-076-AC-22, #619).

### Added

- Type cells `Clock` (the `SemanticId` `ix://quire/native/Clock`) and
  `Quantity<u>` (the identity of the unit artifact `u`), unit and dimension
  tokens bare or `<org>/<repo>::name`, and the optional `importedArtifacts` of
  the `BundleIndex` they resolve through; the `Base`, `Dimension | Exponent` and
  `Dimension | Target | Scale | Offset` tables are refused with
  `semantic.feature-not-extractable`, declared or not, until their readers land
  (PLAT-1356, FR-070-AC-11..14, FR-075-AC-19, CR-214).
- Extraction reports a `symbol-id-collision` warning when two symbols in a
  file share an id (cfg-gated variants, generic trait-impl methods,
  branch redefinitions), naming each declaration; ids are unchanged
  (PLAT-877, FR-051-AC-31).
- `extract_semantic` carries `fieldSources` (the source span of each field's
  row or fence line) and `operationSources` (each operation's parameter rows
  and `Returns:` line), beside `fields` and `operations` (PLAT-175, #420).
- Inline expressions (PLAT-57, FR-071, FR-075): a `Pre:`/`Post:` line or a
  transition `Guard` cell that is not a clause-id reference is carried opaquely
  as `{ kind: "expression", text, sourceSpan }`, in the new top-level
  `operationExpressions` and the new `model.transitions[].guardExpression`, with
  the advisory `semantic.expression-unchecked` (the owning kind is lossy) and
  the error `semantic.empty-expression` for an empty `Pre:`/`Post:` line.
  quire-rs does not parse expressions.
- A `table_row` trace target's `id_column` takes one column name or a list
  (PLAT-313, FR-050-AC-63). `*` in an entry matches any run of characters,
  entries match headers ignoring ASCII case, and a table contributes the ids
  of every matched column in column order, once per row. A list or `*` target
  fails module load when an `obligations:` source binds it by `target:`, and
  never joins a row-binding declaration.
- Trace targets mint from list items and headings (PLAT-316, FR-050-AC-60):
  a `trace_targets` entry takes `from: table_row | list_item | heading`
  (omitted means `table_row`). `list_item` and `heading` declare a `pattern`
  whose capture group 1 is the id, read only inside the target's section.

### Changed

- **Breaking (Rust API), PLAT-877:** `SymbolDiagnostic` and `FileDiagnostic` gain a
  `severity: DiagnosticSeverity` field.

- **Breaking (Rust API), PLAT-313:** `TraceTargetSource::TableRow.id_column` is
  now `IdColumns` (new), not `String`; `TraceTarget::id_column()` returns
  `None` for a list or a name containing `*`, and the new
  `TraceTarget::id_columns()` returns the declaration. Module manifests with a
  scalar `id_column` are unchanged.

- Semantic refusal reasons now carry their manifest location:
  `<code>: <path>: <message>` (for example
  `semantic.export-undeclared: semantic.exports.ghost: ...`), or
  `<code>: <message>` when a refusal has no locus (PLAT-1299, FR-069-AC-14).

- **Breaking (Rust API), PLAT-316:** `TraceTarget.id_column` is replaced by
  `TraceTarget.source: TraceTargetSource`; `TraceTarget::id_column()` returns
  the column for a `table_row` target. Module manifests are unchanged for
  table targets.

- **Breaking, `semantic-v1` edited in place (no v2), FR-075 (PLAT-8, #465):** a population has one `extent`, `closed` or `open`, authored as frontmatter `extent:`, and its members carry no multiplicity. The `population` record is `{ extent, extentSpan, members: [{ type, sourceSpan }] }`; `PopulationMemberDecl.extent` is removed, `PopulationDecl` gains `extent` and `extent_span`, and `PopulationExtent` is new. The population table is a `Type` table; a retired `Type | Extent` table is refused with `semantic.feature-not-extractable`, and a manifest locator that lists `Extent` no longer declares a population table.

### Fixed

- `Spec::with_bundle_package` declares the repository identity `<org>/<repo>`;
  `validate_bundle` passes it to `validate_document_in_bundle`, so
  `## Relationships` rows are checked instead of reporting `no-bundle-package`
  (PLAT-48, quire-rs#437). Without a declared identity behaviour is unchanged.
- A `table_row` assert selects the table under its section whose header
  conforms to its `columns`, so several locators can share one section; with
  no matching table it still fails (PLAT-56, #434).
- A comma or bracketed `enumValues` constraint is refused once with
  `semantic.invalid-constraint-value` naming the `|` form, instead of one
  `unknown-constraint-keyword` per member (PLAT-202, #401).

- A required locator whose value is present but rejected by its `regex` now
  reports reason `regex`, naming the value and the pattern, instead of
  `missing` or `empty` (PLAT-25, PLAT-29; quire-rs#451, #453).
- `validate_document` no longer reports a locator `assert` failure twice when
  the document's `object:` names its own `type` archetype (PLAT-46, #441).
- `semantic.record-invalid` carries a line: the `Relationships` row for
  `relations`, the section heading for `fields`, `clauses` and `operations`,
  and the first line when the key has no source block (PLAT-47, #440).
- A `## Heading` inside a multi-line HTML comment is no longer a heading, so a
  skeleton's own instructions cannot satisfy a required `section_body` locator
  (PLAT-205, #399).
- The bundle index built from documents merges entries sharing an `id`, and
  `semantic.ambiguous-type` fires only for distinct ids (PLAT-208, #398).
- A bare `pattern: <regex>` constraint now reports
  `semantic.invalid-constraint-value` naming the `pattern: /<regex>/` form,
  not `semantic.unknown-constraint-keyword` (PLAT-209, #397).
- Declaration-record validation is skipped while any declaration kind is
  `unavailable`, so a legacy-form artifact no longer fails the data schema as
  an empty record (PLAT-241, #391).
- An archetype declared identically in more than one manifest block registers
  once, ending the `DuplicateArchetype` warning that named a module twice
  (PLAT-322, #222).
- `default_module_root()` now honours `IX_HOME` (`$IX_HOME/filament/modules`),
  matching `quoin`, and falls back to `~/.ix/filament/modules` when it is unset
  or empty (PLAT-107).
- `A..B` ranges in a `Traces To` cell now expand over multi-segment ids, in
  the long form (`IT-002-SC-01..IT-002-SC-06`) and the short form
  (`FR-012-AC-1..3`), so range-interior ids resolve to a declared row
  (PLAT-199).
- The string/comment masks and `strip_source_comments` walk each line in place
  instead of building a char buffer per line, and no longer rescan the line
  prefix at every character: masking a long whitespace-led line was quadratic
  (PLAT-181, PLAT-1248). Masked output is byte-identical.

### Added

- `symbols::trace::trace_id_segments`: the segment-preserving trace-id fold.
  `normalized_trace_id` is now `trace_id_segments(..).concat()`, so a consumer
  needing boundary-aware prefix matching shares the engine's single fold
  (PLAT-898).
- `SymbolGraph::tagged_not_bound`: the enumerable population behind the
  binding census's `tagged - bound` count, with path, line, symbol and the
  first id-shaped token. Read-only; binding is unchanged (PLAT-875).

### Added

- `assert: {max_rows: N}` for `table_row` locators, evaluated like `min_rows`
  (PLAT-27, #452).
- `symmetric: bool` on `edge_types` entries, default false (PLAT-3, #466). The
  engine only carries the marker; the verb registries that mark `peer` and its
  kin live in the modules.

### Changed

- Contract and glossary unit tests use `tempfile::TempDir` guards instead of
  hand-rolled `std::env::temp_dir()` trees, so a failed assertion no longer
  leaks the tree (PLAT-320).

## [0.53.0] — 2026-11-07

### Changed

- Move `jsonschema` from `~0.18` to 0.56.0 (quire-rs#429). 0.18.3 accepts
  documents that draft 2020-12 rejects (`$dynamicRef`); 0.56.0 does not. Over
  every schema and JSON or frontmatter document in this repository (33,012
  schema/instance pairs) verdicts and `(path, keyword)` error sets are
  unchanged apart from that correction. Error text is not part of the
  contract and may differ, and so may which violation is reported first where
  only one is shown (`validate`, record diagnostics): the full set is identical,
  its order is not.
- Breaking for Rust callers: `CompiledArchetype::validator`,
  `frontmatter_validator()` and `data_validator()` now expose
  `jsonschema::Validator` instead of `jsonschema::JSONSchema`.
- A schema with no or an unrecognised `$schema` is still compiled as draft-07,
  as 0.18 did; 0.56 would otherwise default or refuse it and change verdicts.
- `deny.toml` admits `borrow-or-share` (MIT-0), a new transitive dependency.

## [0.52.1] — 2026-11-03

### Fixed

- Allow declared section prose beside model tables in semantic validation
  (#570).

## [0.52.0] — 2026-11-03

### Fixed

- Preserve composite relationship semantics for both unique ISO composition
  inverse labels, `part_of` and `contained_in`.

## [0.51.0] — 2026-11-02

### Fixed

- Coverage distinguishes explicitly module-declared retired verification rows and
  existing retired statuses from live evidence gaps. Withdrawn IDs, statements,
  reasons and actual source backing remain available in the report.

### Changed

- Coverage groups and totals count live targets separately from retired targets;
  `minted_targets` retains both populations and exposes explicit retirement.
- Modules can declare `traceability.vocabularies.retired` verification-cell
  values. Retired criterion matrix entries retain their binders with status
  `retired`, and retirement markers are not treated as verification methods.
- All-retired strict CLI evaluation requires a consumer that recognizes the
  separate retired population; an engine release alone does not update the CLI.

## [0.50.4] — 2026-11-02

### Fixed

- Accept current semantic module manifests and resolve semantic exports against all declared module types, including artifact types.
- Reduce matrix trace-binding time by indexing pending targets and sorting the completed binding graph once.

### Breaking

- Align `assurance-v1` with the current static facts contract by removing the source repository and revision premise.

### Removed

- **Breaking, `assurance-v1` edited in place (no v2):** the `source` premise (`source.repository`, `source.revision`, the 40-hex revision pattern) is removed from the export schema, the `AssuranceExport.source` field, `AssuranceInput.source`, the `AssuranceSource` type, and the `EmptyRepository` / `InvalidRevision` errors. Documents still carrying `source` are rejected (`additionalProperties: false`).
- The module `semantic.semantic_core` version gate: the `semantic.unsupported-semantic-core` refusal at module load, in the binding `extract_semantic` entry and in Filament snapshots is gone, the `semanticCore` request/snapshot input is ignored, and the one embedded bundle is always used; a semantic-core `$ref` in a module schema resolves to the embedded bundle's file whatever its version segment, so `semantic.schema-ref-version` is gone. A `semantic` block no longer needs `semantic_core` (an optional present value is still shape-checked by the upstream schema); `module-ok` no longer declares it.
- **Breaking:** the output field `semanticCore` of the semantic-v1 record (edited in place, no v2), `SemanticModule.semantic_core`, and the `0.1.0` clause-language branch with its `clause-language-0.1.0-cases.json` fixture; `compile_module_schema` no longer takes a semantic-core version and `semantic::embedded::semantic_core_bundle()` takes none (`semantic_core_versions()` is gone).
- quire-bench verification-stack `lockDigest`, `executableDigest` and `artifacts` digests, the built-executable digest check, and the tool's `sha2` dependency.
- The whole quire-bench verification-stack attestation: `--verification-stack` / `VERIFICATION_STACK`, recorded source revisions, remotes and toolchain versions, the attested-revision, remote and toolchain checks (`require_clean` still refuses a dirty tree), the manifest `source_name`, and the `sourceRevision` / `verificationStack` fields of the measurement collection.
- The corpus submodule digest note and `configDigest` reporting (qa-corpus #40) and the `sha2` crates only it needed.
- Recorded `statement_hash`, `configDigest`, `corpusRevision`, `sourceRevision`, per-corpus source/identity/engine revisions, the revision suffix of collection ids and filenames, and `verificationStack` values in `spec/evidence/measurements/*.json`.
- **Breaking, `assurance-v1` edited in place (no v2):** the locator `digest`
  and the obligation `statement_hash` are removed from the export; a locator is
  now `{path, line}`. The schema has `additionalProperties: false`, so
  documents still carrying either member are now rejected.
- `statement_hash` is removed from the `properties-v1` criterion obligation and
  the `coverage-v1` obligation, and `statement_hash` / `normalize_statement`
  are no longer exported from the crate.
- The `unicode-normalization` dependency is removed.
- The computed `clauseSetDigest` (clause-binding-v1) and `beforeDigest` /
  `afterDigest` (clause-diff-v1) fields, their schema entries, and the
  `ClauseSet::computed_digest` function.
- The content-derived symbol identity digest: symbol and Filament graph record
  ids are the JSON array of their identity parts (language, path, qualified
  name, kind), no longer a SHA-256 of them.

## [0.50.3] — 2026-10-16

Patch release for optional module-declared coverage targets.

### Fixed

- Optional declared trace targets with no matching archetype documents or
  sections no longer fail repository coverage. Required targets still report
  missing archetypes, and present tables still report missing id columns.
- Quire’s own TestMatrix headers now match the process module’s `Status` column contract.

## [0.50.2] — 2026-10-07

### Changed

- Bundle validation and reference resolution use the authored index as the navigation document.

### Removed

- The bundle fixture's update-log archetype and the ISO corpus copy of its authoring skeleton.

## [0.50.1] — 2026-10-01

Patch bump: dependency moves and removal of recorded pin copies. No public
API change.

### Changed

- The embedded schema crate moves to `agent-ix-semantic-schema` 0.3.0
  (`semantic-schema-v0.3.0`); `quire-code-parse` moves to quire-code-rs
  v0.2.2.

### Removed

- Recorded versions, SHAs, measurements and pin copies from specs, scripts
  and fixtures (#510).

## [0.50.0] — 2026-10-01

Minor bump (breaking): the embedded semantic-core bundle moves from 0.3.0 to
0.3.2, and the recorded-revision, digest and pin-copy removals land.

### Breaking

- Embeds semantic-core 0.3.2 only (`agent-ix-semantic-schema`
  `semantic-schema-v0.2.1`); a module declaring `semantic.semantic_core:
  0.3.0` no longer loads. Removed recorded revisions/digests/pin copies
  (#507, #503, #504): the embedded version is read from the bundle's own
  `$id`, not a hand-typed constant; `SEMANTIC_CORE_VERSIONS` is replaced by
  `semantic::embedded::semantic_core_versions()` and
  `embedded_semantic_core_version()`.

### Changed

- `quire-code-parse` moves to quire-code-rs v0.2.1.

## [0.49.1] — 2026-10-01

Patch bump: removal of recorded-revision, lock, fingerprint and pin tracking
that protected nothing. No public API change.

### Removed

- Recorded-revision, lock and fingerprint tracking, including the validation
  stack lock and tool-drift check (#502).
- The benchmark `pinned_sha`, the authored clause-set `digest` field and its
  loader verification, and the TC-1825 gate record (#503); emitted
  `clauseSetDigest` / `beforeDigest` / `afterDigest` are kept, now computed
  from content.
- Recorded revisions from tag-precision calibration (#504).

## [0.49.0] — 2026-09-30

Minor bump: the semantic `data_schema` reference loses its pin key, and the
schema-pin fields are removed from every export surface that carried them.

### Changed — behaviour

- **A `data_schema` reference is exactly `{ schema }`; a `digest` key is
  rejected as ambiguous (#499).** The embedded module-manifest schema
  (`agent-ix-semantic-schema` 0.2.0) no longer carries a digest on the
  reference, and the loader refuses a reference that still names one rather
  than guessing which form was meant.
- **`schema_digest` / `schemaDigest` removed from the assurance export,
  `extract_semantic`, the `semantic-v1` output and Filament snapshots
  (#500).** Consumers that read the field must stop; the schema is
  identified by its reference alone.

### Documentation

- Docs now mark the hash/digest/pin pattern as an antipattern (#498).

## [0.48.0] — 2026-09-28

Minor bump: PLAT-1077 (CR-187) changes how legacy trace tags bind and adds
fields to the coverage JSON and the published output-contract schema.

### Changed — behaviour

- **A range inside a trace tag binds nothing, including its own endpoints
  (#495, PLAT-1077, FR-051-AC-28).** Before 0.48.0, a legacy
  `// Trace: A..B` tag bound `A`, and a range in a `verifies` or
  `implements` marker minted one relation keyed on the literal `A..B`. Now
  none of them binds anything: not `A`, not `B`, and no `A..B` relation.
  This applies to every range shape (same-prefix, differing-prefix, short
  suffix) in all three forms: the legacy tag, the `verifies` marker and the
  `implements` marker. `verifies`/`implements` counts can change for any
  corpus carrying either shape. Each such range
  is reported once as a new `range-in-trace-tag` diagnostic (FR-057
  advisory) in `CoverageReport.diagnostics`. Its endpoints do not appear in
  `untracked_symbols`, `unmatched_tags` or mentions. A legacy list that
  continues past a range still binds every other id it names. Totals,
  `unbacked_rows` and `backed` can move for any repo that wrote ranges in
  its tags. Write each id out in full to keep it bound.
- **An obligation's own id counts as declared (#495, R2).** A tag naming a
  derived obligation id, such as an NFR-metric `{document}-M-{row}` id or an
  id rendered from the module's `id_format`, no longer lands in
  `untracked_symbols` or `unmatched_tags`.

### Added

- **`CoverageReport.coverage_matrix` (#495, FR-050-AC-47..51).** This is
  the module's derived obligations grouped by document into
  `requirements[].criteria[]`. Each criterion carries `id`, `statement`,
  `method`, its `binders` (deduplicated by `(path, line, column)`) and a
  computed `status`: `tagged`, `untagged`, `tagged-by-ignored-test` or
  `method-without-symbol`. The field is omitted when the model declares no
  `obligations:` source. `schemas/output/coverage-v1.schema.json` publishes
  it, with new `CoverageMatrixRequirement`, `CoverageMatrixCriterion`,
  `CoverageMatrixBinder` and `CoverageMatrixStatus` `$defs`.
- **`column` and `ignored` on symbols (#495, FR-051-AC-23/27).** `Symbol`,
  `SymbolRecord` and `VerifiesRelation` gain `column`, the 1-based UTF-8
  byte column of the declaration, and `ignored`. On the serialized records,
  `SymbolRecord` and the `coverage_matrix` binder, `ignored` is emitted
  only when true. `ignored` is decided statically per language. In Rust it comes
  from `#[ignore]`, including inside `proptest!`. In TypeScript it comes
  from `xtest`, `xit`, `xdescribe` and `.skip` chains. In Python it comes
  from skip decorators and a module-level or class-level `pytestmark`.
  Conditional forms such as `cfg_attr(…, ignore)`, `skipif` and `xfail` do
  not set it. Test and suite kinds inherit it through their declaration
  site. `xtest`, `xit` and `xdescribe` are now minted as test symbols.
- **Spec (#494):** FR-050-AC-47..51, FR-051-AC-27/28 and TC-1930..1944.

### Fixed

- **Tool-drift audit no longer pins `Cargo.toml`'s version (#496,
  PLAT-1090).** `check_tool_drift.sh` asserted the literal `0.46.0`, so
  `make audit-static` failed for every release after 0.45. That clause
  guarded nothing and has been removed.

## [0.47.1] — 2026-09-22

`v0.47.0`'s git tag doesn't match what got published, for the same reason
`0.46.0` was skipped below: real wheels were dispatched and published from
`main` at a commit the tag never moved to. Between the tag and the publish,
three fixes landed — PLAT-948 (the embedded semantic-core/module-manifest
schema bundle moved from a `build.rs` npm fetch, which never worked in a
real release build, to a plain Cargo `git` dependency on
`agent-ix-semantic-schema`), a `wheels.yml` sparse-checkout fix (`schemas/`
was missing, needed by `src/assurance.rs`/`src/semantic/surface.rs`), and
removal of the stale `CORPUS_TOKEN` from `ci.yml` (the three repos it gated
are all public now). `0.47.1` is the first version whose tag, `Cargo.toml`,
and published wheel content all agree — no code changes from what's already
published under `0.47.0`.

## [0.47.0] — 2026-09-22

`0.46.0` is skipped: `Cargo.toml` staged that version ahead of a real release
cut, and a wheel was hand-published under
that number without a matching tag or CHANGELOG entry — before the PLAT-901
de-vendoring and PLAT-899 semantic-core 0.3.0 work below landed. Reusing
`0.46.0` here would make one version number name two different trees; `0.47.0`
is the first version number this content actually holds.

### Changed

- **`leading_span` is one shared `src/symbols/mod.rs` helper, called by
  `rust.rs`, `python.rs` and `typescript.rs` (PLAT-897).** All three
  adapters independently derived the same rule — a *trailing* comment on
  the previous line (`x = 1  // note`) must not be walked into the next
  declaration's own leading span — and two of them (PLAT-868, PLAT-882)
  independently shipped and caught the identical bug. `rust.rs` had not
  caught it: this hoist gives it the fix for free. The trailing check walks
  back past every annotation-kind sibling to the nearest real code before
  comparing rows, rather than only checking the one sibling immediately
  before the candidate — two (or more) annotation-kind siblings can share
  one physical line (`fn a() {}  /* x */ // y\nfn b() {}`), and a one-hop
  check misses this (PR #485 review F1: measured through TypeScript's own
  production pipeline, an earlier one-hop version of this fix regressed
  `typescript.rs` — `const q = 1; /* x */ // y\nfunction b() {}` moved
  `b.leading_line` from `2` on `main` to `1`). Walking back to real code
  first also makes the comparison immune to whichever grammar's comment
  node does or does not fold a trailing newline into `end_position()`
  (`tree-sitter-rust`'s `doc_comment` child node — `///`/`//!` — does; a
  plain `//` `line_comment` does not; PR #485 review F3). Measured, not
  assumed: this repo's own audit-list differential shows 0 raw-extraction
  deltas across `spec-artifacts-process` (Python) and `filament-ide-rs`
  (TypeScript), and 0 unexplained deltas in `quire-rs`'s own Rust corpus
  (PLAT-897 PR #485's own report); PR review independently re-measured the
  fixed guard at wider scale — 0 deltas across 45,581 Rust symbols in 22
  repos (with a positive control confirming the zero is non-vacuous — the
  two-annotation-sibling shape does occur in the wild, but only before
  `const`/`static`, which this extractor never mints, or after an
  attribute, which the guard correctly declines), 0 deltas across 3,086
  Python/TypeScript symbols, and the global `verifies`/`implements`
  relation set unchanged across 24,110 edges. The blank-line-gap stop
  itself (unchanged by this ticket, shared by all three adapters) is now
  under test for the first time — mutating its threshold to disable it
  left every pre-existing test green — via
  `a_blank_line_before_a_comment_block_excludes_it`.
- **`python-symbols` joins the crate's `default` feature set (PLAT-868,
  #479).** `src/symbols/python.rs` is ported to `tree-sitter` (see "Added"
  below), and the resulting feature is promoted to `default` the same way
  `rust-symbols` already was (PLAT-843) — still gated off for `wasm`, the
  same tree-sitter C-toolchain cross-compilation reason. **This changes what
  every default `cargo build`/`cargo test` links and extracts**: a build
  with no `--features`/`--no-default-features` flag now always contains a
  Python parser, where it previously did not. `--no-default-features
  --features python-symbols` (`make check-python-symbols`, new in this PR)
  is CI-gated to confirm the feature still compiles in isolation, without
  `rust-symbols` also enabled.
- **The vendored `module-manifest.schema.json` is re-vendored from
  filament-core-service `5b2af8b` (#455).** `$defs/ConstructDeclaration`
  gains the optional boolean `immutable` (filament-core-service FR-035-AC-17;
  absent means false). quire-rs's own loader never validated `construct`
  against this schema — it carries `construct` opaquely (#445) and only
  `properties.semantic` is compiled out of the vendored file — so this never
  broke loading here. What it fixed: any consumer that validates a whole
  manifest against **this vendored copy**, including the Python
  `validate_manifest` binding, refused a manifest whose `construct` declares
  `immutable: true` — such as spec-objects-business's `event` — under
  `additionalProperties: false`, before this re-vendor. `immutable` needed no
  loader code change: it already survives to
  `CompiledArchetype::construct()` unchanged, as part of the same opaque raw
  value.
- **A model-table locator declares the table its match key names (#446).**
  `yield_pattern.match: { values: … }` declares the `values` table; a key
  that names no model table (e.g. `values_table`) declares none, and its
  section's tables are refused as `semantic.feature-not-extractable`.
  spec-objects-business at or after its #13 release declares its values
  table under the `values` key.
- **`SemanticExtraction::declaration_record()` returns
  `Result<Value, DeclarationError>` (#446)**, serialized from the typed
  `declaration()`, which also returns a `Result`: `DeclarationError`
  is `MultipleSystemsRecords` when the record holds more than one
  systems-model record, or `Serialize` wrapping a `serde_json::Error`.

### Added

- **`check_tree_sitter_boundary.sh` enforces the tree-sitter dependency
  boundary the `crates/quire-rust-extraction/Cargo.toml` comments were only
  asserting in prose (PLAT-911).** Joins `make audit-static` (globbed,
  `scripts/audits/*.sh`, #353) with no Makefile change. Fails, naming file
  and line, when any `Cargo.toml` other than
  `crates/quire-rust-extraction/Cargo.toml` declares `quire-code-parse` or
  `tree-sitter`/`tree-sitter-<lang>` as a dependency (key form, dotted-table
  header, or a `package = "..."` rename); ignores comments and the
  boundary crate's own manifest. Verified red (a temporary
  `tree-sitter-rust` dependency added to `fuzz/Cargo.toml` failed, naming
  that file and line) and green (removed, passes) before landing — see the
  PR body.
- **`src/symbols/python.rs` ported to `tree-sitter`: FR-051-AC-25 (PLAT-868,
  #479).** Same `quire-rust-extraction` → `quire-code-parse` boundary
  PLAT-843 gave `rust.rs`. Qualified-name/container/kind identity is
  preserved byte-for-byte against the pre-port line-structural scanner
  (measured: 975/975 symbols identity-match across six repos, 0 identity
  deltas — see `reports/2026-09-20-plat868-python-ast-differential.md`).
  Closes PLAT-14 (structural parse to AST) and PLAT-234 (a `black`-wrapped,
  multi-line `@pytest.mark.trace(...)` decorator no longer truncates
  `leading_line`). The hand-written `Quoting`/`scan_line` triple-quote state
  machine (three real defects, #274) is deleted outright — a string's
  content is never a `class_definition`/`function_definition` node to
  tree-sitter, so the whole defect class is structurally impossible rather
  than patched.
- **Structural trace search over the symbol graph: FR-077 (PLAT-844, #477).**
  `SymbolGraph` gains `mentions: Vec<Mention>`, a new additive pass
  (`find_mentions`) that classifies every id-shaped token not already part
  of a `verifies`/`implements` claim into `MentionBucket::EvidenceNearMiss`,
  `ProductionOrphanTag`, or `Mention` — no token is silently dropped from
  all three channels. A new `src/symbols/trace_search.rs` module (no
  trace-tag regex of its own) answers forward queries by exact trace id and
  inverse queries by file, exact `path#qualified_name`, or bare symbol name,
  returning `SearchResult`'s three separate typed fields (`verifies`,
  `implements`, `citations`) rather than one list with a flag; an
  ambiguous bare-name match lists every candidate under
  `ambiguous_matches` instead of picking one. New public types: `Mention`,
  `MentionBucket`, `Query`, `SearchResult`, `Confidence`, and
  `Symbol::bare_name()`. Matching is exact after `normalized_trace_id()`
  normalization — no FR/AC/TC hierarchy expansion. A `quire-cli` `trace`
  subcommand and agent skill are a deliberate follow-up, not part of this
  change.
- **Operation and frame extraction with `Pre:` / `Post:` lines (#431).**
  Under `## Operations`, `Pre:` fills an operation's `pre` and `Post:` its
  `post`; under the `effect-frames` mapping token, `Modifies:`, `Creates:`
  and `Deletes:` lines yield `operationFrames` entries carrying `pre` and
  `post` id lists.
- **Ordered `Features` table for interface feature order (#448).** FR-075
  reads a `Feature | Kind` table into `model.featureOrder`
  (`FeatureOrderDecl { name, kind, source_span }`, `FeatureKind::{Field,
  Operation}`), and `declaration_record()` carries `featureOrder` as the
  ordered names. New error codes `semantic.unknown-feature`,
  `semantic.feature-kind-mismatch`, `semantic.missing-feature`.
- **Systems-model tables extract to typed record keys (#446).** FR-075 reads
  the `part`, `port`, `connection`, and `allocation` tables of
  spec-objects-architecture into `model.part`, `model.port`,
  `model.connection`, and `model.allocation`, and
  `SemanticExtraction::declaration_record()` carries their record keys, so
  those artifacts validate against `Part.json`, `Port.json`,
  `Connection.json`, and `Allocation.json`. New public types in
  `quire_rs::semantic`: `SystemsDecl`, `PartRecord`, `PortRecord`,
  `ConnectionRecord`, `ConnectionEnd`, `AllocationRecord`, `PortDirection`,
  `ConnectionDirection`, `DeclarationRecord`, `SystemsRecord`. New error
  codes `semantic.unknown-reference` and `semantic.reference-kind-mismatch`.
- **Object type `construct` declarations carried through loading (#445).**
  `CompiledArchetype::construct()` returns an object type's `construct`
  declaration as raw `serde_json::Value`, unchanged; `None` when undeclared.
  The vendored `module-manifest.schema.json` is re-vendored from
  filament-core-service `e33070e`, which adds `ConstructDeclaration`.
- **Typed body-extraction context for Rust callers (#442).**
  `SemanticContext::with_body_extraction(&ExtractionDsl)` declares the
  object type's FR-075 model tables, and
  `RequiredSections::from_extraction(&ExtractionDsl)` reads its required
  sections, so a Rust caller no longer round-trips the DSL through JSON.
- **Relationships extraction to semantic-core `RelationDecl[]` (#418).**
  Under the `relationships` mapping token, the `## Relationships`
  `Name | Verb | Target | Multiplicity` table extracts to `relations`,
  `relationSources`, and `availability.relations`, checked against the
  FR-040 edge registry (quoin FR-104). `validate_document_in_bundle`
  qualifies targets under the caller's bundle package.

### Removed

- **`RequiredSections::from_dsl(&Value)` (#442).** It read any JSON that was
  not a valid extraction DSL as "no section required". Pre-1.0 and with no
  compatibility shim: callers deserialize the DSL and use
  `RequiredSections::from_extraction(&ExtractionDsl)`.

### Fixed

- **YAML parsing now uses the maintained YAML Organization engine (#414).**
  The established `serde_yaml` import name now resolves to exact
  `yaml_serde 0.10.7` and `libyaml-rs 0.3.0`; the deprecated
  `serde_yaml`/`unsafe-libyaml` pair is absent from the product lockfile. A
  one-time two-engine corpus differential found no semantic differences, and
  the dependency audit prevents the deprecated package from returning.

- **Canonical CI no longer installs or resolves drifting tools/dependencies.**
  Cargo resolver invocations assert the committed lock, `cargo-audit` is an
  exact version installed by a commit-pinned binary installer, and private
  corpus/dependency jobs fail early with a named `CORPUS_TOKEN` requirement.
  This closes the observed failure where an unchanged workflow pulled a newer
  `kstring` that required Rust 1.96 while CI still selected an older compiler.

- **Governed benchmark exports now remain acceptable to Quoin (#379).** New
  collections use schema v2 and require a validated
  `verification-stack-attestation-v1`. The exporter refuses dirty source,
  mismatched full SHAs/remotes, malformed digests, and ambiguous capability
  sets before producing evidence. Every SHA-pinned benchmark corpus must also
  use a full revision equal to a clean attested source, and any skipped corpus
  aborts governed export instead of silently shrinking the population. The
  five-corpus ratchets are recalibrated explicitly against that restored scope;
  future regressions still fail and every silent-zero sentinel remains exact.
  Retained schema-v1 collections remain historical and read-only.

### Added

- **Generic, rights-aware clause sets.** Modules can reference original or
  explicitly cleared clause-set data without placing any domain's rules in the
  engine. Quire verifies content digests, rights posture, classification and
  output references; evaluates `all`/`any`/`not`/`eq`/`in`/`at_least`
  applicability into `binding`, `not_binding`, or `unresolved`; and compares
  versions without manufacturing a quality score. The crate publishes the
  hand-authored `clause-binding-v1` and `clause-diff-v1` JSON contracts.

- **The published output contract admits instrument provenance (CR-104,
  `agent-ix/quire-cli#68`).** Both `coverage-v1.schema.json` and
  `properties-v1.schema.json` gain an **optional** `engine` object requiring
  `{cli, engine, capabilities}`.

  FR-055-CON-2 previously banned "any other field for the benefit of this
  contract", which read as a ban on this one. It is narrowed to what it was
  arguing for: a payload must not assert its own **contract** version — that
  stays in the `$id`. Which **build** computed the numbers is a different fact,
  and its absence is measured: `quire --version` reports the CLI crate version
  while the engine is a git dependency pinned by tag that no surface reports.
  The installed CLI 0.29.0 pins engine v0.42.0; `binding_census` landed in
  v0.43.0, so every recent ecosystem figure came from a binary that could not
  emit the one signal saying whether the binder read a test — silently.

  `capabilities` is a token list, not version arithmetic: a consumer asserts it
  needs `binding_census`, never that the engine is `>= 0.43.0`. The vocabulary
  is open; the envelope around it is closed. The engine string is verbatim, so a
  `-<n>-g<sha>` suffix is never rounded to the nearest tag.

  **This crate ships the schema only** — it cannot know a CLI version. The
  emitter, the `--version` surface and the envelope conformance test live in
  `quire-cli`, as the `properties` envelope already does. Additive under
  FR-055-CON-3: no existing key changes meaning and no required key is added, so
  every payload valid before this release is valid after it.

## [0.45.0] — 2026-08-23

Localisation. Every fix here changes **where** a finding says to look, never
whether it fires — and three of the four were the same off-by-one arithmetic in
three independent code paths.

Driven by `agent-ix/quoin`'s tier-1 benchmark, whose `finding_localisation_rate`
— the share of confirmed findings whose reported location matches the labelled
one — read **40%** on its first scored run and reads **80%** after this release.

### Fixed

- **A row-scoped assert named the separator, not the row (#254).** Every
  `[assert]` failure carrying a `row_id` pointed one line above the offending
  row, which on a markdown table is `|---|---|`. `coverage` reported the same
  row correctly, so two paths in this crate disagreed about one row's line.
  `TC-991` existed for exactly this criterion and asserted `lines[0] <
  lines[1]` — distinctness and order, which every off-by-N satisfies. It now
  pins absolute lines, and TC-1005 pins the whole-document line with
  frontmatter present.
- **`ears::abs_line` was one short (#257).** The same missing term, backing
  every grammar finding — `ears:*`, `quality:*`, `ac:*` — and every
  `AcClassification.line`. `quire properties` reported a criterion on line 10 as
  line 9. `corpus/declared_tables.rs` had named this as a latent defect since
  #210 and was the only one of the three paths that had it right. **Every
  advisory grammar warning's line moves by +1, to the correct value.**
- **`no_source_symbol` governed two columns and was read from one (#259).** A
  matrix `Type` cell saying `Inspection` was exempted; the identical word in an
  FR Acceptance Criteria `Verification` cell was not. Measured on
  `filament-ide-rs`: 21 exempt, **15 identical rows not**. The exemption now
  also consults each reference declaration's own column — not a new module key,
  so every existing module is fixed now — and strips parentheticals, because
  `Inspection (TC-085)` names the method it annotates and eleven of the fifteen
  are written that way. `no_symbol_rows` 21 → 36; `unbacked_rows` and
  `status_lies` unchanged, so nothing was over-exempted into silence.

### Added

- **`BindingCensus.unbound_example` (#256).** `no-symbol-bound` named the
  LANGUAGE — `path: null`, `value: "rust"` — so a reader holding 1,292 unbound
  symbols across 24 crates was told to search Rust. The census now carries one
  unbound candidate, the lowest `(path, line)` so it is deterministic, at the
  ANNOTATION line because that is what the reader edits; the diagnostic sets
  `path` from it and names it in the message.
- **`catch-all-universal` as a located diagnostic (#261).**
  `coverage.specific_shaped` reported the split and named no criterion. One
  diagnostic per corpus now carries the all-universal document count and one
  criterion at `path:line`. Shape chosen by measurement: a corpus-level
  `specific_shaped == 0` fires on none of five real repositories, and
  per-document fires 147 times across them. Data, not a verdict (FR-050-CON-1).
- **`CriteriaCounts.catch_all_example`**, feeding it. `criteria_counts` now
  passes the real line offset, which was `0` while nothing read a record's line.

Both new payload fields are `skip_serializing_if`-absent when empty, so a report
over a conformant corpus keeps the bytes an earlier engine emitted
(FR-050-AC-7), and both are declared in `schemas/output/coverage-v1.schema.json`,
additive under FR-055-CON-3.

## [0.44.2] — 2026-08-22

Benchmark and test-harness only — `src/` is untouched, so consumers pinning the
engine need not move.

### Fixed

- **The ratchet measured one language (#237, CR-103).** `bench/manifest.json`
  listed `self` and `filament-ide-rs`, both Rust, and the second is skipped
  whenever it sits off its pin — so the benchmark that exists to catch a check
  going wrong measured exactly one Rust repository. That is why 0.44.1's two
  false-positive classes reached a release. `quoin` (TypeScript) and
  `spec-artifacts-process` (Python) are now scored, each being the corpus that
  exposed one of them.
- **The determinism test could not fail.** It called a pure function twice and
  compared. It now asserts the absence of any time-varying field on a scored
  row, verified by adding `generated_at` and watching it fail.

### Added

- **`skeptic.suspicion_rate`** — suspicions over evidence symbols examined.
  Reverting the 0.44.1 guard-list fix moves `quoin` from 0.0 to 99.1 and the
  run exits 1. Baselines: `quoin` 0.0, `spec-artifacts-process` 0.0, `self`
  0.21.
- **A corpus entry may declare a `metrics` allowlist**, so a tree carried for
  language coverage does not thrash a ratchet with its content churn.

## [0.44.1] — 2026-08-22

Both checks 0.44.0 shipped were measured against this crate only, and each
produces false positives elsewhere (`agent-ix/quire-rs#235`, `#229`; reviews
SR-053, SR-054). No API removed; `Metric` gains a required `shape`.

### Fixed

- **The vacuity detector read every language with Rust's guard list (#235,
  CR-102).** `=> {` is a `match` arm in Rust and an **arrow function** in
  TypeScript, so every `vitest` body opened a guard: **549 suspicions from 551
  candidates** on `agent-ix/quoin`, against 2 of 883 here. Sampled three, **3
  rule, 0 real**. TypeScript and Python now carry an empty guard list rather
  than a guessed one. Two further false-positive classes in the same check: a
  guard opening and closing on **one line** was invisible (and the doc comment
  claimed otherwise), and **comments were read as code**.
- **`hollow-denominator` fired on an honest zero (#229, CR-102).** Hollowness is
  a property of **ratios**; for a **count** `matched` and the value are the same
  fact, so `matched: 0` reports that none was found. `coverage.implements` read
  0 of 42 production symbols on `spec-artifacts-process` and 0 of 214 on
  `quire-cli`, both reported as arithmetic over nothing. FR-063-AC-1 stated the
  rule without the exception, so TC-985 validated it faithfully and passed — the
  criterion was wrong, not the test.
- **The silent-zero sentinel exempts counts (#229).** It read `0` only because
  the false positive above satisfied its "no accompanying diagnostic" clause.
  Coupled with `agent-ix/quoin#218`; neither half is safe alone.
- **The `hollow-denominator` message did not compose.** Template and
  substitution each carried their own clause, and `(s)` pluralised by hand.

### Changed

- **`Metric` carries a `shape`** (`ratio` | `count`), required in
  `coverage-v1.schema.json` and emitted on every metric. `Metric::counted` is
  new; `Metric::not_computed` takes the shape.
- `coverage.no_symbol_rows` reports `matched` equal to its value rather than to
  the row total, now that it is declared a count.

## [0.44.0] — 2026-08-22

The skeptic half of the metric-integrity programme (agent-ix/quoin#197). v0.43.0
made the numbers honest; this makes the toolchain measurable and adds the two
finding classes only manual review had ever caught.

### Added

- **The skeptic layer (#235, #236, CR-100, FR-064).** `vacuous-under-guard`
  reports a suite whose every assertion sits behind a narrowing guard — the
  shape of a property suite measured green while checking **2.3%** of its
  samples. `oracle-resembles-implementation` reports an oracle that is a copy of
  the code it judges, which asserts only that the code equals itself. Suspicions
  are **advisory always**: no total, no `--strict`, no exit code.
- **The declarative regression corpus (#232, #233, #234, CR-098, FR-050-AC-29).**
  Six battletest failure families as data, each carrying the filing it
  regresses. Adding a regression is adding a JSON object. `expect` asserts
  **absence** as well as presence — the half that catches a check firing on
  healthy input.
- **The corpus benchmark (#231, CR-099, FR-050-AC-30).** `make bench` scores
  declared metrics against checked-in baselines with ratchet semantics. Three
  refusals: an unreadable corpus is skipped loudly, an unsupplied metric is
  omitted **with its reason**, and a run that can score nothing exits non-zero.
- **The cross-corpus overfit check (#237, CR-101, FR-050-AC-31).** 241
  repositories, compared as a **distribution**: a gain concentrated in one
  repository and a gain spread across many produce the same total and mean
  opposite things.

### Fixed

- **Two vacuous property tests in this crate's own parser suite**, found by the
  new detector on its first run: `tc819_parse_body_never_panics_on_a_foreign_header`
  and `tiers_compose_on_arbitrary_utf8` guard their `prop_assert` on
  `parse_header` returning `Some`, which random `\PC*` input rarely does. The
  first comment even says *"whenever the input is a document at all"* — the
  guard was known and its cost was not. Reported, not yet rewritten.
- **The two `/// TC-89N regression (…)` doc comments** are swept onto a
  delimiter form (spec-artifacts-process CR-038), the single real convention
  loss that change cost across the whole corpus.

### Known limits

- The vacuity detector's first draft also reported *absence of an assertion
  macro*; measured over 921 evidence symbols that was 57 of 65 suspicions and
  **12 of 12 sampled were rule, not real** — in Rust a test fails on panic, so
  no macro is not no oracle. The class was removed rather than tuned.
- `oracle_copies` takes explicit pairs. The join from a criterion's oracle span
  to the implementation it judges needs the `Registry` and the `implements`
  relation, and is not wired.
- Span **boundaries** degrade on long clause-heavy statements (#241), so
  `grounding` counts spans present, never spans correct.

## [0.43.0] — 2026-08-22

Metric-integrity release. Every change below answers one finding from battletest
pass 2 (agent-ix/quoin#197): the toolchain was a good reporter and a poor
skeptic — it published a confident `555/2389 rows backed (23%)` over a corpus
whose declared tag patterns matched **0 of 1,292** evidence symbols, and three
SpecReviews were built on the number.

### Added

- **The binder says what it looked at (#227, CR-093, FR-050-AC-27 /
  FR-051-AC-19).** `binding_census` reports per-language `candidates` / `bound` /
  the declared `forms` consulted, carried **unconditionally** — unlike every
  other list on the report, because a premise that only appears when it fails is
  one a reader cannot lean on when it holds. Two diagnostics: `no-symbol-bound`
  for the unambiguous case, `low-symbol-binding` under a 5% floor reporting both
  counts rather than a verdict.
- **The metric provenance envelope (#229, CR-094, FR-063).** Every headline
  number carries `{name, unit, method, value, population, examined, matched}`, so
  a percentage cannot be emitted without the counts that say whether it measured
  anything. `hollow-denominator` fires when a measurement was offered input, read
  none of it, and published a ratio anyway. `examined` was not in the first
  design — the suite caught that `matched: 0` alone fires on every greenfield
  corpus.
- **`not computed` is a first-class state, folding #226.** That filing reported
  `null`; the engine emits these keys **absent**, verified against two
  repositories. The real ambiguity — absence cannot distinguish "computed, none"
  from "never computed" — is now `Measurement::NotComputed`, carrying the
  condition and **no numbers at all**.
- **The honest properties headline (#230, CR-095, FR-050-AC-28 /
  FR-052-AC-18).** `515/951 extractable (54%)` had 440 of those 515 in the
  `universal` catch-all; the specifically-shaped figure was 78/951 — 8%. Both
  reach the envelope by name. Per-shape span `grounding` is reported alongside,
  because the shapes that said the most carried the fewest spans.
- **A row-scoped assert failure says which row (agent-ix/quire-cli#58, CR-097,
  FR-033-AC-16).** 496 `[assert]` findings over `filament-ide-rs` shared **one
  distinct line per document** and 15 carried a row id. Now every row-scoped
  failure carries the row's own line and its declared `id_column` cell — no new
  declaration and no guessing; an assert without `id_column` gets a line and no
  id.

### Fixed

- **Decomposition keys on quantification, not on the winning label (#228,
  CR-096, FR-052-AC-19).** One condition —
  `if structural == PropertyShape::Universal` — meant an `invariant` statement
  that `quantification` had already succeeded on had its decomposition computed
  and thrown away. Measured on this repository's own `spec/`: fully-grounded
  specific-shape records **1 → 18**, with `universal` unchanged at 96.

### Known limits

- **`grounding` counts spans present, never spans correct.** Hand-reading seven
  newly-spanned records found 2 well-segmented and 5 not; seven `universal`
  records from the shipped path were 4 good and 3 poor, with the same failure
  shapes. The boundary heuristic degrades on long clause-heavy statements and
  that is pre-existing — filed as #241, not fixed here.
- The metric envelope covers the **coverage** payload. `properties --json` and
  `validate`'s surfaces are assembled by `quire-cli` and adopt the type there
  (agent-ix/quire-cli#60).

## [0.42.0] — 2026-08-21

Quality-assurance hardening release: every change below was landed with a
pre-release code review + gap analysis (reviews/2026-08-21-wp3-*.md, SR-051/052)
— the gate v0.41.0 shipped without.

### Added

- **Coverage records carry the 1-based line (#210, CR-089, FR-050-AC-26).**
  `UnbackedRow`, `StatusLie`, `NoSymbolRow`, `UndeclaredStatus`, `UntrackedSymbol`
  gain an optional `line` — omitted, never null, when unrecovered. A finding you
  cannot jump to is a finding someone re-derives by hand.
- **`source_exclude` subtraction is observable (#215, CR-088, FR-050-AC-24/25).**
  The report carries `excluded_source_files`; an invalid glob list refuses loudly
  (all-or-nothing) instead of silently partial-filtering. An over-broad glob now
  reads as configuration, not as missing tests.
- **`shared_trace_ids` — one status-carrying row id bound by N symbols is reported
  (#216, CR-087, FR-050-AC-23).** Advisory-first; v0.41.0 itself shipped two such
  duplicates (TC-943, TC-944 — both resolved here).
- **`vocabulary_coverage` — every declared vocabulary value classified
  owned / excused / unowned (#179, CR-091, FR-059).** Diagnostics carry the
  authored value verbatim so consumers (quoin's advisor) can distinguish
  uncatalogued vocabulary from genuine disagreement without re-deriving.
- **A catalog method entry can state its cost (#190, CR-092, FR-054-CON-6).**
  Stored and surfaced, never interpreted; advisor-side ranking is consumer work.

### Fixed

- **The Test Matrix corruption v0.41.0 shipped (#209) is in a tag for the first
  time**, and the gate that would have caught it now exists: `make validate`
  runs the working-tree engine against the repo's own spec and reconciles the
  on-disk tree against the loaded corpus (#212, SR-051 FND-001) — dogfooding it
  found and repaired 33 matrix rows silently minting nothing (f154fc8).
- **`undeclared_statuses` deduplicates (#213, CR-086)**; the `implements`
  optional-key acceptance got its discrete matrix record (TC-947).
- Foreign-id `Traces To` cells (TC-768/769) and two constraint-table mismatches
  (FR-026/FR-057) no longer fail validation (#218).

### Internal

- **Slash-sweep harness rebuilt before the #211 tail (#217)**: all chains per
  line, span-replace, counted refusals, dirty-tree refusal, and rule R7 — GREEN
  requires the *rewritten* line to be bindable, the guard that would have caught
  the three placebo edits #208 shipped (repaired in-tree: backed 883→886).
- `scripts/corpus.py` tested and import-hardened (#219); the 238-vs-239 corpus
  figure resolved as an attribution error (239 enumerated, 238 scanned after
  exclusions). TS registration scanner grammar pinned through `extract_tree`
  with fixtures (#214, CR-090).

## [0.41.0] — 2026-08-20

### Added

- **`undeclared_statuses` — a status value the model classes as nothing is now a
  reported defect (#192, CR-083, FR-050-AC-21).** `StatusClass::Unknown` had been
  computed and discarded since the class existed: the only consumer asked
  `== Complete`, `Unknown` compared false, and the row left the report. A value a
  module's structural contract *admits* and its traceability model *does not
  class* was therefore exempt from the status-lie check by construction. Measured
  over the 239 `~/dev` repositories, in the one locator that declares
  `column_patterns.Status`: **20 rows across 5 repositories**. The classification
  runs above the backed early-continue, so drift is reported on backed rows too —
  a check that saw only unbacked rows would report a subset and read as complete.
  Additive on the published v1 contract; a conformant corpus omits the key.
  `--strict` deliberately does not gate on it in this release.

- **`traceability.source_exclude` scopes the source-symbol walk (#199, CR-085,
  FR-050-AC-22).** The code walk had one exclusion — the document root — and it is
  the caller's argument, not anything a module can state, so a repository whose
  fixtures deliberately hold trace tags reported them as untracked forever. This
  is a **new key, not a widening of `exclude`**: every existing exclusion is
  applied to a document path, while `spec-artifacts-process` requires trace
  targets to exclude `tests/**` — and 194 of this crate's ~458 `#[trace(` markers
  live under `tests/`. One key meaning both would delete the evidence tree.
  `tests/**` must never appear on `source_exclude`. It can only subtract: a
  `source_exclude` of `spec/**` cannot un-exclude the document root.

### Fixed

- **Curried and line-wrapped TypeScript registrations bind (#189, CR-084,
  FR-051-AC-18).** `it.skipIf(cond)(…)` and `it.each([…])(…)` — the conditional
  and parametrised forms both vitest and jest ship — registered *no symbol at
  all*, as did any registration whose title wrapped onto a later line. With no
  symbol, neither a legacy comment id nor a canonical `trace(…)` call in the body
  had anything to attach to, so migrating to the canonical form would not have
  fixed it. Ecosystem population: **one** occurrence carrying a trace id, so this
  is a latent-authoring-trap fix rather than coverage recovery. The forward scan
  stops at the first non-blank text — a scan that hunted for a quote would name a
  test after an unrelated string, and a wrong symbol name is worse than none.

### Internal

- **One definition of the corpus dedupe rules (#202).** Four sweep harnesses each
  carried their own answer to "which directories are repositories" and they
  disagreed; every gap had already cost a published number. `scripts/corpus.py`
  is the union, taking the strictest correct rule from each — notably a
  `<repo>-task<N>` directory is now *verified* to be a linked worktree rather than
  matched by name.

## [0.40.0] — 2026-08-20

> Entries for 0.34.0–0.39.1 were never written; the convention lapsed and this
> resumes it rather than backfilling six releases.

### Changed

- **Trace binding no longer reads string literals as source (#198).** A symbol's
  attached span includes its body, so any file carrying tag-shaped text inside a
  string bound ids nobody authored — this engine's own suite is built out of such
  fixtures. Legacy textual forms are now matched against a span whose Rust string
  *contents* are blanked, preserving byte length and line breaks so the
  rewrite-suggestion offset arithmetic is unaffected.

  The mask is applied to **legacy forms only**. Canonical markers put their ids
  inside string literals by design (`#[trace("TC-707")]`), so masking before
  matching them would suppress exactly the form the grammar prefers.

  **Consumers may see reported coverage fall.** That is the fix working: the
  bindings it removes were never authored. In this repo it removed four, two of
  which were backing acceptance criteria with tests that verify something else.

### Added

- **The crate now uses the canonical marker itself (#201).** 435 comment tags
  became `#[trace(...)]` attributes via `ix-trace-rs` v0.1.1, a dev-dependency
  with zero runtime dependencies. A malformed id is now a compile error spanned
  to the offending literal. 222 tags stay comments where an attribute has nothing
  to attach to — `fuzz_target!` declares no `fn`, and inline markers sit mid-body.

  The conversion surfaced four ids the comment pattern was silently truncating:
  `rust-comment-id` has no room for a trailing letter, so `TC-526b` matched as
  `TC-526` and bound a different, declared row.

### Fixed

- **Criterion coverage was understated by the comment form (#193).** 403 tags
  written as `// TC-548 (FR-029-AC-1)` bound only their first id, because
  `rust-comment-id` captures from immediately after `//`. Converted to the comma
  form the pattern admits; acceptance-criterion coverage went 64/496 to 361/496.

## [0.33.0] — 2026-08-18

### Added

- **FR-060 — vocabulary references in body-extraction asserts (CR-077).**
  `from_vocabulary:` and `column_vocabularies:` name a declared vocabulary
  instead of restating it, resolved into literal choices at registry
  construction — which is where it must happen, because the vocabulary a
  contract names may be declared by a *different module* than the archetype
  naming it. A reference is legal exactly where its literal counterpart is; an
  unknown name resolves to an empty choice set rather than to "no constraint",
  so a typo cannot silently widen a contract.

- **FR-061 — combinatorial obligations from declared configuration dimensions
  (CR-078).** A module declares which columns hold dimensions, values and
  forbidden combinations; the engine mints one obligation over the interaction
  of every row, carrying `strength`, `dimensions` and `tuples` in the FR-053
  `parameters` map.

  The number is the **t-way tuple count**, deliberately not a covering-array
  size: the minimum array is NP-hard and depends on the generator, while the
  tuple count is a property of the declared space alone. Forbidden combinations
  are first-class and bite at every strength above their own width.

  Three ways to declare nothing are rejected — strength 0 at load, fewer than
  two real dimensions, and a strength above the dimension count — because each
  would read as a declared space demanding coverage of nothing, which is worse
  than absent because it looks answered.

### Fixed

- The `Constraints` tables on FR-058, FR-059 and FR-060 declared
  `ID | Constraint | Verification` where the archetype asserts
  `ID | Constraint | Type | Validation`. Three documents failing the module's
  own contract while describing checks that enforce contracts.

## [0.32.0] — 2026-08-18

### Added

- **FR-059 — declared-vocabulary coverage (CR-076).** A bundle can be 100%
  acceptance-criterion covered and still carry no requirement anywhere for
  reliability or security: every document individually fine, the *set* wrong.
  The generic primitive — *given a declared vocabulary and a declared projection
  onto it, which values does no document claim?* — with ISO 25010 characteristics
  as one instance and test-type and STRIDE coverage as others.

  **The vocabulary is read from the projected archetype's own frontmatter-schema
  `enum`, never restated in the manifest.** A second list would be free to drift
  from the first, which is the defect CR-015 closed.

  Justified absence is first-class: a value recorded in a declared "not
  applicable" field counts as covered, and that record may live on any document
  in the bundle.

  **[RAN]** over 243 `~/dev` bundles: 285/689 NFR documents (41.4%) carry
  `quality_attribute` and 0/2474 FRs do; `safety` is claimed by nothing in the
  ecosystem; and 90 bundles carry no NFR at all. That last figure changed the
  design — an empty projection is one finding rather than one per value, taking
  the sweep from 2792 findings to 1802 without any bundle ceasing to be reported.

  On this corpus the check reports labelling debt more often than quality gaps,
  and the FR says so. Advisory, per-repo settable via FR-057.

## [0.31.1] — 2026-08-18

### Fixed

- A finding for a relation declared `to: []` read "from **any any** document" —
  the article was hardcoded in the message template and already present in the
  noun phrase. Found by the first end-to-end run against `spec-objects-safety`,
  whose `hazard-has-mitigation` relation is exactly that shape. TC-910.

## [0.31.0] — 2026-08-18

The ADR-0011 Phase 2 Wave A + Wave B engine surface.

### Added

- **FR-057 — per-check corpus severity (CR-068).** Corpus findings now carry a
  `<pack>:<check>` severity key (`bundle`, `refs`, `edges`, `trace`), tunable
  through the same FR-048 registry and `--severity` layering the grammars use.
  A module can map one check `off` without touching its siblings.

- **FR-058 — upward-trace completeness (CR-073).** The first analysis class that
  finds a *missing* requirement. Downward coverage answers "is what we wrote
  verified"; nothing answered "is anything missing", and nothing operating over
  existing spec text can, because a requirement nobody wrote leaves no trace to
  follow. A module declares `traceability.required_relations` — `from`, `edges`,
  `to`, `direction`, `check` — and `traceability.acyclic_edges`. The engine holds
  no archetype name, no verb and no chain, so "every hazard must be mitigated"
  is manifest data rather than a second engine check.

- **CR-067 — an `ix://` URI grammar** replacing the previous blacklist, so a
  fully-formed reference in prose resolves whether or not it is in backticks,
  and a bare `ix://` discussing the protocol does not mint an edge.

- **CR-069 — metamorphic property suite** and two writeback fixes found by it.

### Fixed

- **CR-074 — a required relation that cannot be executed now fails at module
  load.** `edges: []` accepts no verb, so nothing satisfies the relation and
  *every* `from` document is reported — hundreds of findings against correctly
  linked documents. A `check` token containing `:` or whitespace leaves the
  relation running at a severity no `--severity` flag and no module override can
  name. A blank verb in `acyclic_edges` walks a graph no edge matches. None is
  visible in the output.

- **CR-075 — a relation naming a document kind nothing has now reports itself.**
  The silent twin of the above: a typo in `from` selects zero documents, so the
  relation checks nothing. Measured — changing `from: FR` to `from: FRR` leaves a
  genuine orphan requirement unreported and the whole run clean. Verbs are
  deliberately excluded from this rule; FR-041-AC-2 permits verbs absent from
  `edge_types`, and a misspelt verb already fails loudly.

### Repository

- `mutants.out/` and `mutants.out.old/` — 178 files of `cargo-mutants` run
  output — untracked. `.gitignore` no longer ignores `*.proptest-regressions`:
  those files are how a discovered counterexample stays discovered.

## [0.30.1] — 2026-08-17

### Fixed

- **The Python wheel could not be built at all** since v0.29.0. FR-056 added
  `ambiguous` to `GrammarVocabularies` and two PyO3 struct literals in
  `src/python/mod.rs` were never updated, so `--features python` failed to
  compile with `missing field \`ambiguous\``. v0.29.0 and v0.30.0 both shipped
  in that state; it surfaced only when the wheel job was finally dispatched.

  `CLAUDE.md` already required it — *"any change to `src/grammar/`,
  `src/python/`, or `tests/python/` must also pass `make ci-python`"* — and
  nothing enforced it, which is the same gap that let TC-715 sit asserting
  renamed check ids.

### Changed

- **`make ci` now runs `check-python`.** `cargo check --features python` needs
  no wheel and no interpreter, so a missing field can no longer reach a tag. It
  does **not** replace `make ci-python`, which runs the binding suite and
  remains the only verification of the PyO3-parity criteria. It builds in its
  own `CARGO_TARGET_DIR`: `--features python` resolves a different feature set,
  and sharing the default target dir makes the next `cargo test` link against
  artifacts from the other set — surfacing as bogus "trait `Serialize` is not
  implemented" errors on types that plainly derive it.

## [0.30.0] — 2026-08-17

The post-merge review of the ADR-0011 P1 wave (agent-ix/quire-rs#81), landed.
Four tickets — a red release tree, and three FRs whose Test Matrix read ✅ over
behaviour the code did not have.

**The pattern worth naming.** In every one of the three, the acceptance criterion
was written at the *function* boundary and verified against the helper that
implements half of it, so the suite could not tell "implemented" from
"implemented and reachable". FR-053-AC-8's diagnostic was returned by `derive`
and dropped by its only caller; FR-054's derived vocabularies were computed
correctly and read by nothing; FR-056's collection gate admitted fewer statements
than its checks judged. Each test passed. None of them was testing the surface a
consumer reads.

### Added

- **FR-054-AC-11 — an uncatalogued verification method is reported**
  (agent-ix/quire-rs#152, **CR-064**). The catalog shipped with two vocabularies
  derived from it, `verification_method` and `verification_class`, and **nothing
  read them** — so a `Verification` cell saying `CI Gate` sat in the report
  looking exactly like one saying `Test`. Measured across the ecosystem: **55 of
  577** obligations declared a method matching no catalog entry, and quoin's
  conformance check skipped every one of them silently, which meant the
  requirements whose verification is least well defined were the ones nothing
  questioned.

  Reported as a coverage diagnostic (`uncatalogued-verification-method`), never
  a grammar finding and never an error (new CON-5) — whether the gap fails a
  build is the consuming workflow's policy. One diagnostic per distinct
  (source, method) pair with the row count and an example document, and total
  silence when no module declares a catalog, because an absent catalog cannot
  answer the question.

### Fixed

- **FR-056's quality pack reached fewer statements than it claimed, and pointed
  at the wrong line when it did** (agent-ix/quire-rs#153, **CR-065**). New
  AC-10..13 and CON-5.
  - **Table findings now carry the row's line** (TC-876). Every `Constraints`
    finding reported the section heading's line, so five flawed rows produced
    five findings at one line.
  - **All four modals are collected** (TC-877). The prose gate admitted `shall`
    and `should` while `mixed-modal` judges four, so "The parser must reject
    adequate input" reached no check at all.
  - **`by <deadline>` and `by <sort key>` no longer count as an agent**
    (TC-878). The old suppressor accepted any word after `by`, so "shall be
    written by 12:00" and "shall be sorted by name" silenced the finding. An
    agent wrapped in emphasis or a code span now *does* count, which the old
    regex rejected. New CON-5 records the direction to err in.
  - **`AmbiguityTermDef` rejects unknown fields** (TC-879), as
    `VerificationMethodDef` always did.

  **[RAN]** the fit check on both trees over the same 3,342 documents in 239
  repositories: `agentless-passive` 680 → **668**, `ambiguous-term` 146 → **161**,
  `mixed-modal` 130 → **131**, documents with ≥1 finding 675 (20.2%) → **688
  (20.6%)**. The `agentless-passive` fall is markup-wrapped agents ceasing to be
  false positives, outnumbering the sort keys and deadlines that ceased to be
  false negatives; the `ambiguous-term` rise is 15 `must`/`may` requirements no
  check had ever seen.

- **FR-053 said five things the code did not do** (agent-ix/quire-rs#151,
  **CR-063**), each ✅ in the matrix because its AC was verified against the
  helper rather than against the surface a consumer reads.
  - **AC-8's diagnostic did not exist.** `derive` returns skipped rows and
    `coverage.rs` discarded them; a row whose statement cell is empty was
    dropped silently from every payload. Skipped rows now become a
    `obligation-row-states-nothing` coverage diagnostic naming the document and
    the row ordinal (TC-870).
  - **NFC is applied for real** (TC-871). The Behavior section always said
    "Unicode NFC, then trim, then collapse"; `normalize_statement` skipped the
    NFC on a dependency argument. `unicode-normalization` is added — an editor
    rewriting a decomposed accent was otherwise indistinguishable from a
    reworded requirement, which is the false-positive suspect link the FR itself
    says gets a detector switched off.
  - **Record order is source *declaration* order** (TC-872), not source name.
    The two look identical for a single-source module, which is how the
    divergence survived review.
  - **AC-11 corrected** to match its own test, the `skip_serializing_if`
    attribute and the published schema: the empty `obligations` list is
    **absent**, which is what preserves FR-050-AC-7 byte-identity.
  - **New AC-14 — `exclude:` binds both surfaces** (TC-873).
    `classify_document_criteria` now takes the document's path and applies the
    same globs `derive` does. Before, a criterion in an excluded fixture minted
    nothing in the rollup and still carried an `obligation` in
    `properties --json` — which is what spec-correctness generates tests from,
    so it became a generated test tagged for an id nothing could ever back.

### Changed

- **Breaking (library):** `classify_document_criteria` takes a fourth argument,
  `path: Option<&Path>`. `None` preserves the old behaviour for content with no
  location (stdin); callers that read from a file should pass it so `exclude:`
  can apply.

- **The v0.29.0 tree failed two of its own gates** (agent-ix/quire-rs#150), found
  by the post-merge review of the ADR-0011 P1 wave. `TC-853` was **flaky**:
  `tests/verification_catalog.rs`'s `merged()` built its fixture in a temp
  directory keyed on the process id, and tests in one binary share a pid and run
  on parallel threads — so one test's `remove_dir_all` could race another's
  `load_from`, which is how the merge was observed to yield two methods instead
  of three. Each call now takes a per-test suffix, matching the `tmpdir(suffix)`
  convention the rest of the suite already uses. `cargo fmt --check` also
  reported drift in eight files across #144–#148, including a visibly
  mis-indented struct literal in `src/loader/mod.rs`; the tree is formatted.
  Verified: `make ci` green, `TC-853` 20/20 in isolation and 5/5 full parallel
  suite runs.

Closes agent-ix/quire-rs#150, #151, #152, #153.

## [0.29.0] — 2026-08-17

The engine half of the ADR-0011 verification program (agent-ix/quire-rs#81, P1),
released as one version because the **engine-before-module** rule means every
key below must be released before `spec-artifacts-process` may declare it — and
two releases would have blocked that module twice.

Four new FRs, 39 new acceptance criteria, all backed. **Every addition is
skip-when-empty**: a module that declares none of the new blocks produces a
byte-identical `coverage --json` payload, which the CR-057 baseline gate proves
rather than asserts.

### Added

- **FR-053 — the obligation record**, the quire↔quoin contract ADR 0011 names
  and neither side had. Requirement id + normalized statement **content hash** +
  verification method + parameters + criticality, derived from what the author
  already wrote — choosing an acceptance criterion's `Verification` method *is*
  minting the obligation. Which rows state obligations is module data
  (`traceability.obligations:`), so the engine knows the shape and never a
  column name, a method name or an archetype. Two source forms: `target:`
  inherits from a declared trace target, so an AC is not declared twice and the
  obligation id is by construction the id the rollup already keys on; and
  `archetype:` + `section:` + `id_format:` covers rows minting no id of their
  own — the NFR `Measurement and Evaluation` table, present in **19 of 19** of
  this repo's NFRs, where every row is a quantified obligation and none has an
  `ID` column. Declaring both origins or neither fails at parse.

  **The hash deliberately does not reuse the CR-017 mask**, which the ticket
  proposed. `mask_code_spans` replaces a code span's *contents* with `x` so a
  quoted keyword reads as a mention — right for grammar detection, wrong for a
  hash: ``reject a `foo` token`` and ``reject a `bar` token`` mask identically,
  and a suspect-link detector built on that stays silent through the exact
  rename it exists to catch. Normalization is NFC + trim + whitespace collapse.
  TC-831..TC-843.

- **FR-054 — the verification-method catalog.** `verification_catalog:` is a
  map of method id → {name, class, definition, evidence kind, applicability,
  tooling}, merged first-wins. Unlike the other vocabularies a re-declared id
  **is** reported (`DuplicateVerificationMethod`): two modules disagreeing about
  what `mutation-testing` means is a collision an operator must see. `class` is
  a **free string**, not a closed IADT enum, and `applicability:` is **opaque** —
  stored and surfaced, never interpreted — because deciding which requirement a
  rule matches is the advisor's judgement. `Registry::column_vocabulary` becomes
  a real named lookup answering `verification_method` and `verification_class`,
  both **derived from the merged catalog**, which is what makes it a single
  source rather than a fourth copy. TC-844..TC-853.

- **FR-055 — the published JSON output contract.** `schemas/output/coverage-v1.schema.json`
  and `properties-v1.schema.json`, hand-authored (`schemars` stays banned —
  deriving them would make the contract a shadow of the implementation, changing
  silently whenever a struct did). The version lives in the `$id` and filename,
  never in the payload (FR-008-AC-5 stands). The conformance gate validates the
  **CR-057 byte-golden baseline**, so one corpus carries both gates and a payload
  change fails both unless the schema moves with it. TC-854..TC-860.

- **FR-056 — the requirement-quality lint pack**, three checks under a new
  `quality:` grammar id so FR-048 can silence or promote 29148 quality
  independently of EARS conformance: `ambiguous-term` (closed,
  module-extensible denylist), `agentless-passive` (`shall be <participle>` with
  no `by <agent>`), `mixed-modal`. Advisory on arrival.

  **[RAN]** the CR-014 fit check *before* shipping — `cargo run --example
  fr056_fit_check` over `~/dev`, **239 repositories, 3,335 FR/NFR/StR
  documents**, worktrees deduped: `agentless-passive` 678, `ambiguous-term` 145,
  `mixed-modal` 130, and **674/3,335 = 20.2%** of documents carry at least one.
  Dogfooded at **22.4%** on this repo's own spec. Unlike the check CR-014
  retired, detection here is exact by construction — a closed list, a syntactic
  shape, a token count — so the question was the rate, not the precision.
  TC-861..TC-869.

### Changed

- `Registry` gains `verification_catalog()`, `ambiguity_terms()`,
  `ambiguity_terms_matcher()`; `column_vocabulary` answers three names where it
  matched one hardcoded string.
- `AcClassification` gains `obligation`; `CoverageReport` gains `obligations`.
  Both absent when empty.
- `GrammarVocabularies` gains `ambiguous`. Constructing one by struct literal
  needs the new field; `GrammarVocabularies::defaults()` is unchanged.

### Deferred

- **`from_vocabulary` on `LocatorAssert`** — the decision #133 left to Specify.
  Resolving a vocabulary reference inside an assert must happen after the
  cross-module merge, which means either threading a `Registry` through
  `evaluate_assert` or rewriting compiled archetypes at registry construction.
  Each is a real change with its own acceptance surface, against a duplication
  currently held honest by a passing test. Filed as agent-ix/quire-rs#146 with
  the design recorded; the *lookup* half ships here.

Closes agent-ix/quire-rs#82, #133, #134, #83.

## [0.28.0] — 2026-08-17

`archetype:` is the only trace-target origin. The `document:` path-binding form
is deleted. Cut so the ADR-0011 verification program (agent-ix/quire-rs#81) —
whose P1 track adds manifest keys under the engine-before-module rule — starts
from a released baseline rather than from unreleased `main`.

### Breaking

- **A module declaring `document:` on a trace target or a document reference no
  longer loads.** The nested structs are `deny_unknown_fields`, so the retired
  key is rejected rather than silently ignored: a module that has not migrated
  fails loudly instead of minting nothing. Migration is one line per
  declaration — replace the path with the `archetype:` that types the document,
  and scope fixture data with `exclude:`. `spec-artifacts-process` v0.14.0 ships
  the matching collapse, nine declarations to three.

### Changed

- **FR-050-AC-15 / AC-19 (CR-062)** — `archetype:` is the single required origin
  for a trace target and a document reference alike. The `document:` form
  existed for exactly one reason, recorded verbatim in `traceability.rs`:
  "`spec/tests.md` is on `DEFAULT_SKIP`, so archetype binding alone cannot see
  the file 184 repos call their Test Matrix." Type-driven corpus membership
  (#73, v0.26.0) deleted that premise, and what remained cost coverage, because
  path binding **enumerates**: the module declared three near-identical targets,
  one per filename the ecosystem happens to use, and reached nothing nested — a
  correctly authored matrix at `spec/<module>/matrix/tests.md` minted zero ids.
  TC-829 and TC-830 replace TC-802.

  **[RAN]** `scripts/sweep_coverage.py` over `~/dev`, 238 repositories,
  worktrees deduped, with the matching `spec-artifacts-process` collapse: dead
  trace tags fall from **1,401 occurrences / 1,052 distinct ids to 1,207 / 873**.
  The whole change is one repository — `filament-ide-rs`, **214 → 20** dead
  tags, rollup 17/850 → **473/2,184** rows backed — because it is the only
  repository authoring nested module matrices today, and the shape the ecosystem
  is moving toward, which is what makes enumeration the wrong contract rather
  than merely an inelegant one. Rebinding `test-case` alone leaves 49 dead tags
  there: `traces-to` and `functional-coverage` were path-bound too and could not
  read the nested matrices they describe.

- **`exclude:` is load-bearing, not optional.** Archetype binding is what lets a
  fixture matrix mint phantom ids — a fixture exercising the `TestMatrix`
  contract legitimately *is* `type: TestMatrix`. That concern kept path binding
  alive through CR-038 (67 phantom ids, 50 of them reported "backed"); it is
  answered by exclusion rather than by enumeration.

- **A mistyped matrix now mints nothing**, where under path binding frontmatter
  was irrelevant to minting. **[RAN]** 14 of 184 ecosystem matrices were untyped
  or mistyped, 6 of them real matrices carrying a Test Case Summary
  (agent-ix/quire-rs#75). Left alone this change would have taken repositories
  minting zero test-case ids from 154 to **159** — the exact regression #75
  existed to prevent. All six were corrected first and the sweep re-run:
  **153**, one better than the path-bound baseline. Zero matrices in the
  ecosystem are frontmatter-less, so the case that could have gone silently
  invisible is empty.

### Removed

- **`ScanContext::harvest`, the harvest cache, and `HarvestError`** — the
  off-corpus reader that existed only to serve path binding.
- **The `unreadable-declared-document` and `absent-declared-document`
  diagnostics.** CR-059 shipped them in v0.27.0 for the code path this release
  deletes — the right call for the interim, dead now. A minting document that
  cannot be read is the walk's `DocumentUnreadable` / `MissingUuid`, strictly
  better than the silent `None` the off-corpus reader returned.
  `archetype-matches-nothing` is the surviving reason, and a misspelled
  archetype the surviving shape of the same fault. TC-825 is retired with the
  split it pinned.

### Added

- `scripts/sweep_coverage.py` — the ecosystem dead-trace-tag sweep
  (agent-ix/quire-rs#78). It re-derives #72's numbers with a *released* engine
  and an *explicit* module path, the two things the 2026-08-14 measurement got
  wrong: an engine without CR-061 reads resolved tags as dead, and
  `~/.ix/filament/modules` lags the source tree. Dedupe rules match
  `scripts/classify_matrices.py` so the two sweeps count the same population.

Closes agent-ix/quire-rs#74.

## [0.27.0] — 2026-08-16

The three SR-007 blockers (CR-059..CR-061), reviewed as a stack by SpecReview
**SR-008**: measured against the real `spec-artifacts-process` module, diagnostics
went 6 → 0 with no status lies, TC-577 and TC-579 backed. Released so corpus
measurements run on an engine that binds leaf evidence — a sweep on 0.26.0
undercounts resolved trace tags (agent-ix/quire-rs#78).

### Added

- **FR-051-AC-17 (CR-061)** — `trace::bind` binds **leaf evidence**, not
  only test functions: `SymbolKind::Benchmark` (a `#[bench]`, or a
  function a `criterion_group!` registers) and `SymbolKind::FuzzTarget`
  (a `fuzz_target!` invocation, which declares no `fn` and so minted no
  symbol at all) now carry trace bindings. Containers and plain functions
  still bind nothing — a `mod tests` block must not inherit its members'
  markers, and production doc comments citing an acceptance criterion are
  not backing for it. TC-577 and TC-579 go 🚧 → ✅. TC-502 does **not**:
  a shell audit is never opened by the extractor, which reads
  `.rs`/`.py`/`.ts`. TC-827, TC-828.
- **FR-050-AC-13/15 (CR-060)** — a **model-level** `traceability.exclude:`,
  whose matching documents mint no trace ids, contribute no reference
  rows, and are not classified for criteria. (Document validation is
  unaffected — an excluded fixture is still schema-checked.) `exclude:` scoped the
  declarations but never the CR-028 criteria walk, which has no
  declaration to hang one on — so deliberately malformed fixture data
  inflated `totals.criteria` / `totals.property_shaped` and was
  body-parsed anyway. The new key scopes the criteria walk *and* every
  declaration, in addition to each declaration's own `exclude:`, and
  merges across modules as a union. Exclusion globs are now compiled once
  per model rather than per pattern per question. **Report change**: a
  repository declaring the new key with criteria under those paths sees
  smaller criteria totals. TC-826.

### Fixed

- **FR-050-AC-19 (CR-059)** — an **absent** declared auxiliary
  `document:` is no longer reported as an unreadable one. CR-054
  flattened `io::Error` at the point of the read, so `NotFound` — the
  ordinary case for an optional declaration a fleet module ships across
  200+ repositories — was indistinguishable from permission denied or a
  directory where a file was expected. Six such diagnostics fired on
  this repository's own spec. `absent-declared-document` is a new
  machine reason, reported only when the model minted nothing at all,
  the rule `archetype-matches-nothing` already used;
  `unreadable-declared-document` narrows to the always-wrong case and is
  still reported either way. `quire validate` reports the same two
  tokens. TC-825.

## [0.26.0] — 2026-08-16

The post-ship review of the #90 program (SpecReview **SR-006**, verdict
FAIL) landed nine changes. Two are behavior fixes on public API; the rest
are gates for claims that had none. Closes agent-ix/quire-rs#107, #108,
#109, #111, #112, #114, #115 and the engine halves of #110 and #113
(umbrella #106).

### Fixed

- **FR-005-AC-7 (CR-050)** — `parse_body` no longer panics when handed a
  `Header` parsed from a different string. `Header` is owned and stored
  beside an owned text, so the pair is constructible from safe, public,
  PyO3/wasm-reachable API, and the private body offset was sliced
  unchecked: out of bounds on a shorter string, char-boundary inside a
  multi-byte character. The offset is re-derived from the string actually
  given — one `is_char_boundary` on the correct path. TC-819.
- **FR-024-AC-12 (CR-051)** — the frontmatter-less bridge emits a
  **distinct machine reason** for the malformed flavor
  (`malformed-frontmatter`) instead of tagging both `no-frontmatter`. The
  engine had the distinction and the bridge dropped it, so only the human
  message differed. TC-820.
- **FR-050-AC-19 (CR-054)** — a declaration that selects nothing is now
  reported instead of failing open: an unreadable declared `document:`
  (previously `.ok()?`, swallowing every IO error), a declared archetype
  no document has when the model minted nothing, and a model with no
  trace targets. `CoverageReport.diagnostics` is absent when empty, so
  FR-050-AC-7 byte-identity holds. TC-822.
- **FR-044-AC-8 (CR-055)** — the glossary heading pre-filter matched the
  raw title verbatim while the lookup it gates normalizes ISO section
  numbering, so `## 3.2 Ubiquitous Language` stopped contributing terms
  and shrank the composed EARS lexicon in silence. TC-823.
- **(CR-056)** — the code walk's excluded subtree is compared by
  **identity**, not by exact path: on a case-insensitive filesystem
  `<scope>/Spec` satisfied the caller's `is_dir()` check while `==` never
  matched it, so every spec document was ingested a second time as
  source. Symlinked roots resolve too.

### Added

- **FR-005-AC-8 (CR-052)** — a checked-in golden corpus pins
  `parse_document` byte-for-byte against a snapshot captured from the
  engine **before** the CR-046 tier split. The current engine reproduces
  it exactly. TC-821.
- **FR-050-AC-20 (CR-057)** — the byte-identity property that CR-045,
  CR-047 and CR-049 rest their correctness argument on gets an actual
  gate: a fixture corpus exercising the whole reconciliation surface,
  its report checked in and byte-diffed, regenerated only by
  `make coverage-baseline-update`. TC-824.

### Changed

- **(CR-053)** — FR-024-AC-9's three compensating controls are enforced
  end to end. `check_no_shared_mutable.sh` joins the ci.yml
  `audit-static` job and `sanitize` joins `make hardening`; the audit
  matches exemptions by repo-relative path and exact source line, fails
  on a stale entry, prints every `why`, and covers `LazyLock`, `Cell`,
  `RefCell`, `thread_local!`, `static mut` and `unsafe impl Sync` across
  `src/corpus` **and** `src/python`. TC-816 widens to 8 threads × 16
  documents plus the rayon-forcing shape `python::load_repo` runs.
- **(CR-058)** — `spec/tests.md` reports zero status lies, down from ten.
  The AC→TC headline is reworded as **mapping** completeness, and
  performance criteria get one treatment across all user stories.
- Internal: `parse_header_status` removes a second copying frontmatter
  extraction from the walk, and `is_document` stops copying the body to
  answer a yes/no question (CR-046 leftovers).

## [0.25.0] — 2026-08-15

Bodies are lazy: the corpus parses headers at load and each document's
body on first touch, exactly once. Coverage parses only the archetypes
its model declares. And a frontmatter-less file inside the document root
warns instead of vanishing. Completes umbrella agent-ix/quire-rs#90.

### Added

- **FR-050-AC-18 (CR-049)** — coverage's body selection is
  declaration-driven: a corpus document whose archetype no trace target,
  document reference, or grammar binding names keeps its body
  unmaterialised through the whole rollup — selection decided on the
  header tier, never by filename, `exclude:` globs applying after
  selection — while the report stays byte-identical to a full-parse
  engine (AC-7 is the whole gate). Emergent from the CR-047 lazy tier: no
  new API, no mode flag. TC-818. (agent-ix/quire-rs#94, umbrella #90)

- **FR-024-AC-10 inverted (CR-048)** — a frontmatter-less `.md` under the
  walked root emits one non-fatal `Diagnostic::DocumentWithoutFrontmatter`
  naming its path (malformed-block flavor distinguished); exit code
  unchanged, the file still contributes nothing. CR-044's silence was
  justified only by tolerating the repo-root walk CR-045 removed — inside
  `spec/` a missing front block is almost certainly an authoring mistake,
  and silence made it a real error nobody ever saw. Never re-suppressed by
  filename. `validate_bundle` bridges the diagnostic into `BundleReport`
  warnings (reason `no-frontmatter`) in both postures, so `quire validate`
  shows it. TC-807 updated. (agent-ix/quire-rs#95, umbrella #90)

### Breaking

- **FR-025-AC-7..8, NFR-017-AC-4 (CR-047)** — `LoadedDocument.doc` (public
  field) is replaced by accessors: `raw()` (verbatim text), `frontmatter()`,
  `concept_type()`, `body()` (first-touch parse — exactly once, no filesystem
  read, concurrent first accessors receive the identical value), plus
  `from_parsed(path, id, uuid, doc)` for constructing one from an
  already-parsed `QuireDocument`. `load_repo` no longer parses bodies:
  `len`/`by_id`/`by_type`/`diagnostics` and the FR-026/027 edge queries
  complete with zero body parses. FR-024-AC-9 narrows to the walk fan-out;
  `check_no_shared_mutable.sh` widens its pattern to `OnceLock`/`OnceCell`
  and gains a named exemption list. The PyO3 `load_repo` binding is
  unchanged in shape (bodies are forced in parallel with the GIL released).
  TC-815..817. (agent-ix/quire-rs#93, umbrella #90)

## [0.24.0] — 2026-08-15

`validate_bundle` states the two roots separately.

### Breaking

- **FR-049-AC-9 (CR-045)** — `validate_bundle` takes the two roots
  separately: `document_root` (locates the root `index.md`) and
  `reference_root` (the base for model-declared `document:`/`exclude:`
  paths, which modules author against the repository scope). A corpus
  walked from `<scope>/spec` with one conflated root silently un-minted
  every path-bound trace target — 123 spurious `dangling-trace-reference`
  findings on this repo's own spec. `validate_bundle_at(root, …)` is
  unchanged (both roots = `root`). TC-814.

## [0.23.0] — 2026-08-15

The document walk is bounded to a caller-supplied root, and the parse
splits into a cheap header tier and an expensive body tier.

### Added

- **FR-005-AC-5..6 (CR-046)** — `parse_document` splits into two tiers:
  `parse_header(md) -> Option<Header>` (one frontmatter extraction, no body
  work, no input copy; `None` = not a document per the CR-044 rule) and
  `parse_body(md, &Header) -> QuireDocument`, with `parse_document`
  composing them — signature and outputs unchanged, pinned by a composition
  proptest. `Header` carries `id`/`type_`/`uuid` **and the full frontmatter
  map**. `walk::parse_one` decides membership + identity via `parse_header`,
  retiring `read_identity` and the duplicate post-parse `extract_frontmatter`
  from CR-044 — a non-document now costs one read and one failed fence check.
  TC-812, TC-813. (agent-ix/quire-rs#92, umbrella #90)

- **FR-050-AC-17 (CR-045)** — the walk is bounded to a caller-supplied
  **document root**. `quire coverage` derives two distinct roots from its one
  `--scope`: document root `<scope>/spec` for `Spec::from_path`, code root
  `<scope>` for symbol extraction, excluding the document root — documents are
  not source. New `symbols::extract_tree_excluding(root, exclude)`;
  `extract_tree(root)` is unchanged and equal to an empty exclusion. The
  phantom `[--source <DIR>]` flag is withdrawn from FR-050 — both roots derive
  from `--scope`, no manifest key, no flag. A scope with no `spec/` is a named
  diagnostic in the CLI, never a silent fallback to the wider tree. The
  repo-root crawl this fixes is what produced the 9,172 frontmatter errors
  across 223 repos that CR-044 silenced at the membership layer; they are now
  gone because the files are never visited, not because they were classified
  away. TC-809; TC-810/TC-811 land with the `quire-cli` two-root derivation.
  (agent-ix/quire-rs#91, umbrella #90)

## [0.22.0] — 2026-08-15

Corpus membership is type-driven. The filename skip list is gone.

### Breaking

- **`WalkOptions::skip_names` is removed.** It is `pub` and re-exported from the
  crate root. Nothing in `src/` constructed a non-default `WalkOptions`; the
  only in-crate consumers were `corpus/spec.rs` and `corpus/glossary.rs`, both
  using `Default`. A downstream crate that set `skip_names` should delete the
  field — the behavior it configured no longer exists.

### Added

- **FR-024-AC-10 (CR-044)** — a markdown file is a corpus document iff it
  carries a **frontmatter block**. Filename plays no part. `DEFAULT_SKIP`,
  `WalkOptions::skip_names` and `is_skipped` are deleted; a file with no
  frontmatter is dropped **silently**, with no diagnostic, which is what
  actually retires the `README.md` entry and generalizes to every stray `.md` —
  a CHANGELOG, an AGENTS file, a design note — without the engine knowing any of
  their names. Frontmatter present but naming an unregistered type is still a
  document, triaged by validation as before (error under `Strict`, warning under
  `Okf`). TC-807.

  The constant was never a decision. It began in
  `filament-parser-lib/filament_parser/loader.py` as a **graph-ingestion**
  filter — commit `1d17b6f`: the listed files *"validate via quire as their own
  archetypes but are **not graph nodes**"* — and quire-rs `8dc32a5` copied it
  into `load_repo`, a **validation** loader, where *"not a graph node"* became
  *"not a document."* The engine could not load the canonical instance of
  `TestMatrix`, a type its own module registers.

  **[RAN]** `scripts/classify_matrices.py` over `~/dev`, worktrees and
  `-task<N>` copies deduped: of 184 matrices at a bound path, **0 carry no
  frontmatter block**; 170 are typed `TestMatrix` and are unaffected; 14 are
  mis-typed (10 declaring `type: index` — those documents saying they are not
  matrices), of which 6 mint rows today. Against that, **20 real matrices across
  9 repos become visible for the first time**, 12 of them minting, in filename
  conventions no enumeration covered — `spec/test-matrix.md`,
  `spec/test_matrix.md`, `spec/traceability_matrix.md`, `spec/*/matrix/tests.md`.

- **FR-024-AC-11 (CR-044)** — `glossary_terms_from_path` applies the same
  membership rule. It scans raw text rather than building a `Spec` and inherited
  the skip through `discover_files`, so its scope would have silently widened to
  every stray `.md`, letting a file that is not a document define a repository's
  ubiquitous language. The rule now lives once, in `walk::is_document`. TC-808.

### Changed

- **`NON_ARTIFACT_FILES` reduced to `{index.md, log.md}`.** The `README.md`
  entry is permanently dead under the frontmatter rule. The `tests.md` entry
  would have become a live suppression of a genuine index gap: a `TestMatrix` is
  an artifact and an index that omits it is incomplete. **[RAN]** 4 of 180 repos
  with a `spec/tests.md` already list it in `spec/index.md`, so **172 now report
  `index-incomplete`** — authoring debt the suppression was hiding. FR-038 and
  FR-038-AC-5 updated to match.
- `tests/spec_dogfood.rs::spec_documents` goes through `load_repo` instead of a
  hand-rolled `read_dir` recursion. It walked by hand precisely so TC-794 could
  reach `spec/tests.md` — the type-driven rule, implemented in a test, as a
  workaround for the engine not implementing it. Third independent markdown
  walker in the tree; now the second.

Closes agent-ix/quire-rs#63, #73, #76, #77. Review: `SR-005`
(`reviews/2026-08-15-cr044-type-driven-membership.md`).

## [0.21.0] — 2026-08-14

A legacy trace comment carrying a list binds every id it carries.

### Added

- **FR-051-AC-16 (CR-043)** — a legacy textual form mints one `verifies`
  relation per trace id its match carries. `marker_ids` already comma-split a
  canonical marker's argument list, so `#[trace("TC-001", "FR-007-AC-1")]` bound
  both ids; `legacy_id` returned capture group 1 whole, so
  `// Trace: FR-001-AC-1, FR-001-AC-2` bound the first and silently dropped the
  rest. **[RAN]** 98 such lines across `~/dev`, worktrees and `-task<N>` copies
  excluded: **205 ids binding to nothing across 17 repos**, spanning every
  declared legacy shape and all three languages.

  A form declaring `id_format` is unchanged — `TC-{1}` renders over a function
  name, which cannot carry a list. One match is one authored line, so a listed
  match yields one rewrite suggestion naming all its ids rather than N
  conflicting single-id rewrites.

  **The engine half alone converts nothing.** `Trace:\s*(ID)` matches once and
  stops at the comma, so capture group 1 is already a single id. The declared
  patterns must widen their id group to a list — that half lands in
  `spec-artifacts-process` and is what turns the 205 into coverage.

  Closes agent-ix/quire-rs#68.

## [0.20.0] — 2026-08-14

Phase D groundwork: the symbol adapters stop losing whole files, and the
traceability model learns two things it could not express.

### Added

- **FR-050-AC-15 (CR-038)** — declared **path scoping**. A trace target or
  document reference may carry `exclude:` globs, and may declare `archetype`
  and `document` together. Scanning `spec-artifacts-process` by archetype had
  been minting 67 test-case ids from deliberately malformed fixtures and reading
  50 of them as *backed*, because a fixture reusing `TC-017` collides with the
  real one.
- **FR-050-AC-16 (CR-041)** — module-declared `no_source_symbol` verification
  methods. A row verified by an agent-behaviour eval or by inspection cannot
  carry a trace tag, so reporting it as a status lie asserts something its own
  declared method makes impossible. The exemption changes the verdict and never
  the facts: the row stays in `unbacked_rows` and the counts are untouched.
- **FR-051-AC-14 (CR-039)** — one lexer pass per file in the TypeScript adapter,
  replacing three functions that each re-derived comment/string/template state.
- **FR-051-AC-15 (CR-040)** — the same for Rust, taught raw strings (`r#"…"#`),
  lifetimes (`&'a str`), character literals and **nesting** block comments.
- **FR-019, FR-020, FR-022 (CR-042)** — the v0.2 block model is authored as
  requirements for the first time. It shipped without documents, which is how
  10 matrix rows kept claiming `apply_block_patch`, an API the render removal
  deleted.

### Fixed

- 33 of this crate's own source files — every one holding a `r#"…"#` JSON
  fixture — were rejected as `unbalanced braces` and yielded **zero** symbols,
  so every trace tag in them bound to nothing. Skipped files: 33 → 1.
- `flatten_into_registry` merged `vocabularies` field by field, silently
  dropping any key added after `test_type`.

### Removed

- **FR-021** (block edit API) is retired. Its whole surface was render-dependent;
  US-006/US-007's acceptance criteria had already been retired for that reason.

### Measured

On this crate's own matrix, with no row edited to get there:

```
status lies   140 → 7
backed rows   144/907 → 358/926
```

The 7 remaining are untaggable rather than overclaiming — four verified in other
repos, a criterion bench, a fuzz target, and one asserting an absence.

Matrix at 488/488. TC-801..TC-805 added.

## [0.18.0] — 2026-08-08

Phase B of the acceptance-criteria property-testing program (#17, #20).

### Added

- **Acceptance-criteria property classification** (FR-052): a second,
  orthogonal shape axis over the same `ac` binding. A closed
  `PropertyShape` enum under one fixed precedence, `{domain, precondition,
  oracle}` spans that are statement-relative and carry both byte offsets
  and their own text, `row_id` and a `signals` audit trail on each record,
  and a module `property_idioms` registry demoted to a **booster** so
  CON-4 keeps extraction coverage independent of it. Never a
  `GrammarFinding`, never addressable by a `grammar_severity` key, so
  `--strict` immunity holds by construction (CON-1). New exports:
  `classify_document_properties`, `classify_document_criteria`,
  `AcClassification`, `PropertyShape`, `PropertyIdioms`, `AcPropertyCounts`.
- **`Extraction`, the three-valued outcome** (FR-052-AC-16/17, CR-033):
  `extractable | candidate | not-extractable`, derived from `(property,
  extractable)` and feeding back into neither. `candidate` names a
  metamorphic label the structural pass did not corroborate — a generator
  MAY emit and MUST mark the test as requiring review. Closes #46.
- **Coverage criteria counts** (FR-050-AC-13): `CoverageReport.criteria`
  plus two `CoverageTotals` counts, emitted as an all-or-nothing pair so a
  JSON consumer never sees one without the other.
- **Recall widening** (CR-030): the universal determiner is read at two
  further bounded subject positions. One of three candidate widenings
  cleared the ≥85% precision gate fixed in advance; the other two were
  deleted rather than narrowed.
- **PyO3 `classify_properties`** with full field parity.
- **Dogfood gate** (FR-048-AC-11): this repo's own `spec/` is judged under
  the severity promotion its published module ships.

### Fixed

- Four `ac` checker defects the CON-1 promotion sweep exposed
  (CR-024/025/026): the pair idiom tied to its separator, `Then` counted
  outside a Given/When/Then criterion, a vacuous predicate firing on a
  common noun, and a backtick run masking only to its first tick.

### Changed

- `ac:vacuous-outcome` and `ac:non-singular` are promoted to `error` in
  the `spec-artifacts-iso` manifest (CR-027). **`DEFAULT_SEVERITY` is
  unchanged** — the engine still ships every `ac` check advisory.

## [0.1.0] — unreleased

The initial implementation pass. Lays down every layer of the v1 spec
(parse → query → load → render → extract → harvest) plus the hardening
scaffolding (fuzz, miri, mutants, audit, perf bands, parity).

### Added

- **Parser** (FR-005/006/007/008/009): `parse_document`,
  `extract_frontmatter`, `QuireDocument` / `QuireSection`. BOM-strip,
  CRLF-tolerant frontmatter, fence-aware ATX heading walk, byte-exact
  section slicing (no `.strip()`), ASCII-only slug-line IDs.
- **Query** (FR-010): `section`, `sections`, `parse_table`,
  `parse_tables`, `table_from_section`, `parse_bullet_list`,
  `extract_diagrams`, `search`. Regex driver compiles once via
  `OnceLock`. TS parity for case-insensitive heading match +
  section-number prefix stripping.
- **Loader** (FR-013/014): filesystem-first archetype loader.
  `IX_SCHEMA_PATH` env-var resolution, tilde expansion, canonical-path
  dedup, symlink-loop guard, file-not-dir / permission-denied
  diagnostics. `Registry::{load_from, load_strict, from_env,
  from_default}`. First-wins archetype + module collisions with
  shadow-queryable `archetype_in_module`. Per-archetype failures
  aggregate without aborting the load.
- **Schema validation** (FR-002): `apply_patch(archetype, current,
  patch)` deep-merges then validates the merged result. JSON
  Pointer → dotted field path conversion for NFR-005 error shape.
- **Render** (FR-001/004/017): strict `minijinja::Environment`,
  `{% include %}` / `{% extends %}` rejected at load time, `render`
  returns `RenderOutput { markdown, diagnostics }`, `render_by_name`
  + `render_with_env` entry points.
- **Schema surface** (FR-003): `Registry::schema_for(name)` returns
  the loaded JSON Schema verbatim. No `schemars` dep.
- **Extract / DSL** (FR-011/016/018): six Locator primitives,
  fallback chains via `Locator::Fallback`, single-yield + multi-yield
  evaluators, `emit_edges`. `per_match` Locators evaluate against
  the iteration unit's local scope. DSL structural validation at
  load time (mutually-exclusive `match`/`iterate_over`, unknown keys,
  missing `from:`).
- **Edge harvesting** (FR-015): `harvest_edges` walks structured
  `relationships:` block + 6 sugar fields in canonical order + DSL
  `emit_edges`. Targets normalized via `RelationshipResolver`
  (Identity / Mock / Ix-Uri reference impls). Dedup by
  `(source, type, target)` first-wins.
- **Error shape** (NFR-005): `QuireError` with 13 variants. Display
  strings carry variant name + load-bearing identifier; never leak
  serde / validator internal debug forms. `format_violation` truncates
  the observed preview at 80 chars on a char boundary.
- **Diagnostics** (FR-017): non-fatal `Diagnostic` enum + collector;
  `Diagnostics::by_kind` filter. Surfaced from `Registry`,
  `ExtractionResult`, `EdgeHarvest`, `RenderOutput`.
- **Tracing** (NFR-008): feature-gated `tracing` spans at every hot
  entry (`parse`, `render`, `apply_patch`, `extract`, `harvest_edges`,
  `load`). Zero cost when the feature is off.
- **Determinism** (NFR-006): proptest no-panic harness for
  `parse_document` (10 000 cases) and `apply_patch` (10 000 cases);
  byte-exact slice round-trip proptest (10 000 cases); 64-thread
  cross-thread `render` / `parse` / `harvest_edges` determinism tests.
- **Parity** (FR-012, StR-002, StR-003):
  - Parser parity: 88 tests transliterated from the TS + Py
    reference suites.
  - Render parity: 10 cases (8 ISO archetypes + 2 demo) compared
    byte-exact against Python+Jinja2 reference via the regen pipeline
    in `scripts/regenerate_parity_fixtures.sh`. CI fails on drift
    between regen and committed expecteds.
  - Real-document parser sweep: 61 markdown files across 4 corpora,
    asserting no panic + byte-exact stitch + well-formed slug IDs.
- **Perf gates** (NFR-001/002/007): criterion benches for render,
  parse, load, validator; `scripts/check_perf_regression.sh`
  enforces a 10 % band against the stored baseline (CI caches the
  baseline across runs).
- **Hardening** (NFR-011/012/013/014): 6 cargo-fuzz targets covering
  parse, frontmatter, apply_patch, DSL, manifest, schema. Weekly
  miri, mutants, fuzz; daily cargo-audit + on every PR. 6 static
  audit scripts (`check_no_net_deps`, `check_no_schemars`,
  `check_no_shellout`, `check_dep_pins`, `check_hashmap_audit`,
  `verify_cookiecutter_inheritance`).
- **Validator-crate ADR** (NFR-009): `spec/assets/adr/0001-validator-crate.md`
  decides `jsonschema ~0.18` with rationale and bench-baseline pointer.

### Notes for downstream

- Registry-shared clones: `Registry::clone()` is `Arc<Inner>`-cheap.
- `RelationshipResolver` is a trait object friendly bound; consumers
  can ship their own (e.g. an ix-cli-aware) impl.
- The crate ships zero `unsafe` blocks (NFR-003); the `audit-unsafe`
  baseline is empty.
- No network deps in `Cargo.lock` (NFR-013 / FR-013-AC-6, enforced by
  `check_no_net_deps.sh`).
