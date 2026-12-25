---
id: FR-099
title: "Change impact analysis from source diffs"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-062"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-077"
    type: "references"
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-022-review-source-change-impact"
    type: "implements"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-007"
    type: "traces_to"
---
# FR-099: Change impact analysis from source diffs

## Description

When a consumer supplies a source change between two revisions, the Quire-RS
impact engine SHALL report the changed symbols, tests selected by the
change, related implementations, and any part of the change that it could not
connect to requirement links or tests.

The engine reuses the existing source-symbol extraction and the
[`implements` relation](./FR-062-implements-relation.md) and trace search
([FR-077](./FR-077-trace-search-index.md)). It does not define another marker
grammar or reinterpret the binder's result. Each returned test and related
symbol names the chain of diff evidence, symbol, and exact trace id that led to
it. Tests added or edited by the diff are selected directly. Tests that claim
an id implemented by changed code are selected by exact id. Other code
implementing those ids is listed for review.

The engine treats ids as complete identifiers, not as a language hierarchy.
An id such as `FR-099` does not imply `FR-099-AC-1`; code that implements
individual criteria must declare those criterion ids. An id with a repository
prefix such as `FSpec-FR-…` remains distinct from a similarly numbered local
`FR-…` id.

The covered languages are Rust (`.rs`), TypeScript with JavaScript (`.ts`, `.tsx`
and the extensions of FR-051-AC-94), Python
(`.py`), C#, Java, Go, C and C++, using the symbol extraction of
[FR-051](./FR-051-source-symbol-extraction.md). FR-051-AC-60 gives the file
extensions of C and C++, FR-051-AC-96 that of C#, FR-051-AC-100 that of Java, FR-051-AC-105 that of Go, and FR-051-AC-71 decides when a
`.h` is C++. Their extraction is opt-in, so a build can be without it. An id connects code and tests
across these languages: a changed Rust function selects a Python test that
verifies the same id. Every other language is uncovered, Ada
included. A changed file in an uncovered language is reported as not
analyzed, and a test written in one is never selected. If a change includes
uncovered or unavailable source, the report identifies it as such rather than
treating it as a change with no affected symbols. For each changed file the
report says whether it was analyzed, so that "checked, nothing found" and "not
checked" are different results.

Caller following covers Rust and Go source. Dependency-move analysis covers Rust source
only.

The source locations and reason chains make the findings interpretable by
assurance owners and reviewers ([StR-007](../stakeholder/StR-007-source-grounded-assurance-data.md)).

Out of scope: choosing or serializing the CLI command's human and machine
formats; running selected tests; building or executing the changed project;
inferring requirement-to-criterion hierarchies; type resolution; and remote
fetching of source or specification repositories that were not supplied to the
engine.

## Inputs

- The repository source at a base revision and a head revision, together with
  the change between them.
- The traceability model and specification artifacts available to the analysis.
- The ids that resolve in the supplied specification (`available_spec_ids`).
- The ids whose specification could not be loaded (`unavailable_spec_ids`). An
  entry is an artifact or criterion id, or the name of an unread page, which may
  begin with an artifact id (`FR-902-some-title`).
- For a repository with Go source, its `go.mod` files at each revision.
- An optional finite caller-search depth for following calls from unlinked
  changed symbols.
- For a dependency revision move, the old and new revision identifiers and
  the corresponding upstream source snapshots when available.

## Outputs

- For each changed file and revision side: its language, whether it was
  analyzed, and the tag relations that could not be read in it.
- Changed symbols and changed lines, each identified by repository-relative
  path and revision side.
- Selected tests, related implementing symbols, and a reason chain for every
  result.
- Link and extraction findings, including unresolved or uncovered changes.
- Dependency-move evidence and caller-search evidence when those analyses are
  requested.

## Behavior

- When the engine cannot read a supplied base or head revision, the engine SHALL
  return an error that identifies the unavailable or invalid revision.
- The engine SHALL NOT return an empty impact report for a change it could not
  read.
- For each changed file, the engine SHALL report one analysis status for each
  revision side that holds the file, also when no line changed on that side:
  analyzed, partly analyzed, uncovered language, language not in this build, or
  unreadable.
- When a change names a file without changed lines, the engine SHALL report the
  source as not supplied on each side that does not hold it. When the other side
  holds an empty file, this does not apply: the addition or deletion of an empty
  file changes no line.
- When a changed TypeScript, Python, C or C++ file has a syntax error that
  extraction tolerates, the engine SHALL report the file as partly analyzed,
  because a symbol inside the error could be missing.
- When extraction reports a definition or a test registration that it did not
  read in a changed file, the engine SHALL report the file as partly analyzed.
  A registration that this analysis resolves in another file is read.
- When extraction drops the tag of a C or C++ test because its body has a syntax
  error, the engine SHALL report the file as partly analyzed.
- For a `.h` file, the engine SHALL report the language that extraction read it
  as, C or C++.
- When the traceability model declares no readable tag form of a relation
  (`verifies` or `implements`) for the language of a changed file,
  the engine SHALL name that relation as unread for the file.
- When a changed test is in a file whose `verifies` tags are unread,
  the engine SHALL report a finding.
- The engine SHALL map changed lines in both revisions to the symbols
  whose source spans contain them. The span of a symbol starts at the
  attributes, decorators and comments attached to it, so that a change of a tag
  alone changes the symbol. When a changed symbol is nested in a
  container, the engine SHALL also include enclosing extracted containers
  that carry requirement links relevant to that change.
- The engine SHALL represent deleted symbols from the base revision.
- The engine SHALL represent added symbols from the head revision.
- The engine SHALL NOT treat the symbol that stands for a whole TypeScript or
  Python file as a changed symbol.
- The engine SHALL retain each changed line that maps to no extracted symbol
  as an unmapped-change record naming its path, revision side, and line range.
- The engine SHALL select every test symbol added or edited by the diff. A test
  that the change only shortens is edited too: when a changed base-side line is in
  a test that the head revision still holds, the engine SHALL select that test.
- When a changed line is in a test suite, or in a hook of a Unity program, and in no
  test, the engine SHALL select every test that it finds to run the changed code. For
  a suite these are its own tests and the tests of each suite that names it as a base
  class. For a Unity hook these are the tests of its file and the tests that a
  runner registers together with them.
- For each such line, the engine SHALL also report that shared test code changed,
  with its path, side, symbol and line range, because the tests found do not prove
  that there are no others. The finding asks for a run of the whole suite. It says
  nothing against a tag.
- The engine SHALL omit that finding only for a TypeScript `describe` block that shows
  all its tests. Such a block stands directly in the file or in another `describe`
  block, and each of its members is a test that extraction read, a hook, a
  declaration, a comment, or a block that shows all its tests. A call of anything
  else outside a function body could register a test. A class, a fixture and a Unity
  program can always be used from another place under another name.
- When a changed Python test is in a class that other code names, the engine SHALL
  report the same finding for the test, because another class can inherit it.
- When a changed C# test is in a class that is abstract, that another class names as
  a base, or that a `using` alias stands for, the engine SHALL report the same
  finding for the test.
- The engine SHALL treat a changed blank line as no change. This does not hold for a
  blank line in a string or a comment, directly below a comment, or after a line that
  ends in a backslash: there it can change a value, part a tag from its declaration,
  or end a statement. A change of indentation is a change.
- When a C or C++ file calls `RUN_TEST`, `run_test` or `UnityDefaultTestRun` with
  the name of a function, the engine SHALL treat that function as a test, also when
  another function than `main` makes the call or another supplied file defines the
  function. This is wider than FR-051-AC-62, which reads one file at a time.
- When a C or C++ file with such a call also defines or undefines one of these three
  names as a macro, outside a literally disabled part, the engine SHALL register no
  function by the calls in that file. They do what that file says.
- When the engine ignores the registrations of a file for this reason, the engine SHALL
  report the file and the line of the definition.
- For each selected test, the engine SHALL include a filter for a test runner of
  the test's own language and the kind of that filter.
- For a Rust test, the filter SHALL be the qualified test name, a substring
  filter for the Rust test runner.
- For a Python test, the filter SHALL be the pytest node id
  `<path>::<class>::<function>`, relative to the repository root, with every
  enclosing class and without a parameter suffix.
- For a TypeScript test, the filter SHALL be a regular expression for the
  test-name option of vitest and jest (`-t`), used together with the path of the
  test. It is the title with its regular-expression characters escaped, and each
  part that is computed when the test runs (`${...}`, `%s`, `$name`) replaced by
  a wildcard. It can match more tests than the selected one, never fewer.
- When no filter can be expressed for a test, the engine SHALL report that the
  test has none. This holds for a TypeScript title with no fixed text and for a
  Python test function nested in another function.
- For a GoogleTest test, the filter SHALL be a value of `--gtest_filter`:
  `<suite>.<name>` for `TEST` and `TEST_F`, `*<suite>.<name>/*` for `TEST_P`,
  `<suite>/*.<name>` for `TYPED_TEST` and `*<suite>/*.<name>` for `TYPED_TEST_P`. A
  pattern can match more tests than the selected one, never fewer.
- When a GoogleTest test is disabled, the engine SHALL give a filter of a separate
  kind, because the program runs the test only with
  `--gtest_also_run_disabled_tests`.
- For a CppUTest test, the filter SHALL be the arguments `-sg <group> -sn <name>` of
  its program, with `-ri` before them for an `IGNORE_TEST`.
- For a Unity test, the engine SHALL report that the test has no filter: whether a
  Unity program takes one is decided when it is built.
- For a Go test, the filter SHALL be the arguments after `go test`, of the kind
  `go_test`: `./<package folder> -run '^TestX$'`, with the folder relative to the module.
- For a Go benchmark, the engine SHALL give `-run '^$' -bench '^BenchmarkX$'` instead.
- For a Go fuzz target, the engine SHALL give `-run '^FuzzX$'`, which runs its seed cases.
- When the nearest `go.mod` above a Go test is not at the root of the repository, or the
  repository holds more than one, the engine SHALL put `-C <module folder>` first.
- When a Go test file has a `//go:build` line that needs custom tags, the engine SHALL add
  `-tags=<a,b>` with the smallest set of tags that makes the line true, and the first such
  set in the order of the line on a tie. A term `go1.N` at or below the version of the
  module's `go` line is true.
- When the build constraint of a Go test file, its file name included
  (`pump_linux_test.go`), needs a platform or toolchain term (an operating system, an
  architecture, `unix`, `cgo`, `race`, a later `go1.N`), or no set of tags makes it true,
  the engine SHALL report that the test is not runnable as given, name the term, and give
  no filter.
- When no `go.mod` stands above a Go test, the engine SHALL report that the test has no
  filter.
- The engine SHALL NOT give a filter of one language's runner for a test in
  another language.
- The engine SHALL NOT present a deleted test as a test to run.
- When a changed symbol has an `implements` relation, the engine SHALL select
  every test whose `verifies` relation carries the same exact id.
- When a changed symbol has an `implements` relation, the engine SHALL list
  every other symbol whose `implements` relation carries that exact id.
- Every selected test and related symbol SHALL carry at least one complete
  reason chain. A chain SHALL identify the originating changed path and line
  range, the changed or directly edited test symbol, the implementing symbol
  when applicable, and the exact relation id that connects them.
- The engine SHALL use the identifier normalization defined by FR-077 when
  matching relation ids.
- The engine SHALL compare the entire normalized id.
- The engine SHALL NOT expand a requirement id into its acceptance-criterion
  ids or infer equivalence from a numeric suffix.
- The engine SHALL preserve the full spelling of an id from another repository.
- The engine SHALL NOT collapse an id from another repository into a local id.
- When a changed production symbol has no bound `implements` relation, the
  engine SHALL report it as unlinked. When the change only deletes the tag of a
  symbol that the head revision still holds, the engine SHALL report that symbol as
  unlinked too. In every covered language except Rust, a test suite and a symbol
  inside a test or a test suite are not production symbols. In C and C++, these are
  test suites: a GoogleTest fixture of a test in the same file and a CppUTest group.
  A C# or Java type that holds a test is a test suite too. `main`, `setUp` and `tearDown` of a Unity program and a function that registers
  Unity tests are its hooks, not production symbols. A C++ or C# namespace is not one
  either: it only names a scope.
- The engine SHALL NOT report a symbol of a generated Go file as unlinked: its generator,
  not the file, is where a tag could stand. Its changed lines SHALL stay unmapped, and
  the engine SHALL search the callers of its changed functions as it does for an unlinked
  one.
- When a test changed on the head side verifies an id, the engine SHALL check
  that id against the supplied specification artifacts as it checks the id of
  an `implements` relation. An id on the base side of a test is not checked: the
  change removes or replaces it.
- The engine SHALL distinguish an id that fails to resolve in supplied
  specification artifacts, an id whose specification is unavailable, and a
  source marker that does not bind to the symbol.
- A criterion id (`-AC-n`, `-CON-n` or `-VC-n`) that no supplied list holds SHALL be
  reported as one whose specification is unavailable when the id of its requirement is
  unavailable and not available: the unread page can state the criterion. When the
  requirement id is available, the page was read and the id fails to resolve.
- An unavailable entry that begins with an artifact id, as the file name of an unread
  page does (`FR-902-some-title`), SHALL also count as that artifact id being
  unavailable, unless the id is available.
- Each such finding SHALL name the qualified name of the changed symbol it
  belongs to and the revision side (base or head) of that symbol.
- The engine SHALL report a path-qualified or otherwise non-binding Rust
  attribute, Python decorator, TypeScript decorator or TypeScript wrapper call
  containing a requirement id as non-binding, on a production symbol and on a
  test.
- When a changed TypeScript test binds no id, the engine SHALL check each id in
  a string of its body, because a TypeScript test declares its ids in a call.
- The engine SHALL check each id in the comment block above a changed C or C++
  symbol that the symbol does not bind, because that block is where it declares its
  ids. When the symbol binds another id, an id that the specification holds SHALL be
  reported only when its comment starts as the binding one does. Other text, such as
  "see FR-002", names a requirement and claims nothing.
- When a changed TypeScript test binds an id, the engine SHALL check each id in a
  string that stands in a call of the same name as the binding one.
- When a changed line of a TypeScript or Python file is in no symbol,
  the engine SHALL report an id in a string on that line that names no requirement.
- The engine SHALL NOT report a token as an id when its prefix is one that no
  supplied specification id has, unless the token is in marker syntax. `UTF-8`
  is such a token.
- The engine SHALL NOT report a non-binding marker as a successful link.
- The engine SHALL use FR-062 binding results and FR-077 mention records for
  this check.
- The engine SHALL NOT implement a second trace-marker grammar.
- When source extraction or specification lookup is unavailable for a changed
  file or id, the engine SHALL report the affected scope as unavailable or
  unverifiable.
- The engine SHALL NOT present an incomplete analysis as an empty selection or
  as evidence that remaining tests are unaffected.
- The engine SHALL report a selection as complete only when all of these hold:
  - each changed file was read in full, in a covered language, on each side that has
    changed lines and on the head side;
  - each changed line is in a selected or deleted test, in code that carries a
    requirement link, or in a `describe` block that shows all its tests;
  - for each id that the selection looks up, every test tag in the head revision that
    names the id was read;
  - no other finding is reported.
- When a changed line has none of these outcomes and no finding, the engine SHALL
  report it as an unmapped change, also when a symbol holds it. A line of a C++
  namespace outside its members is such a line, and so is a line of a TypeScript test
  outside any `describe` block whose title is computed.
- When a changed line holds a symbol with an outcome and also other code of the same
  body, the engine SHALL report the line as an unmapped change, unless each part of it
  has an outcome. A line range does not tell which part changed.
- When a test tag in the head revision names an id that the selection looks up and
  does not bind, the engine SHALL report the tag with its path, line and symbol,
  also when the change does not touch the file. Such a tag stands above a Unity
  function that no supplied file registers, on a test with a syntax error, on a test
  with a computed title, or on a Python class or module. An id range in a tag is one
  too. A title, a comment or a docstring that only names the id is no such tag.
- When the traceability model declares no `verifies` form for a language and the head
  revision holds tests in it, the engine SHALL report that the test tags of that
  language are unread when it looks up an id.
- When a supplied head file in an uncovered language names an id that the selection
  looks up, in any case and with `_` for `-`, the engine SHALL report the file as
  unsupported source. Files that hold no tests by their kind are exempt: Markdown,
  AsciiDoc, reStructuredText, plain text, JSON, TOML, lock files, CSV, SVG, CSS,
  QSL and `go.mod` files. Every other file is reported, one without an ending included.
- The engine SHALL treat each test of the Unity fixture extension that extraction reads
  (FR-051-AC-104) as a test, whether or not a group runner lists it, and SHALL report
  that it has no filter.
- `TEST_SETUP`, `TEST_TEAR_DOWN` and `TEST_GROUP_RUNNER` of a fixture group are hooks
  of a Unity program. For such a hook the engine SHALL select the tests of its group in
  every supplied C file.
- When the head revision holds a file that extraction could not read, the engine SHALL
  report the file for every change, so that the selection is incomplete.
- The engine SHALL follow extracted caller edges to linked symbols no farther
  than the supplied finite depth when caller following is requested for an
  unlinked changed symbol.
- When caller following reaches one or more linked symbols, the engine SHALL
  return linked callers at the nearest reached depth.
- When caller following is requested for a changed symbol in a language other
  than Rust and Go, the engine SHALL report that the callers of that symbol were not
  searched.
- The engine SHALL NOT present a search that was not done as a search that found
  no callers.
- The engine SHALL derive Rust caller edges from Rust call-site syntax and the
  extracted Rust symbol identities.
- The engine SHALL resolve a Rust call site only when its statically named callee
  path matches exactly one extracted Rust symbol path.
- The engine SHALL report a Rust call site as unresolved when its callee is dynamic,
  ambiguous, aliased, or does not match one extracted Rust symbol path exactly.
- The engine SHALL NOT use type resolution or infer call edges through macros,
  function pointers, or dynamic dispatch.
- The engine SHALL derive Go caller edges from Go call sites and the extracted Go symbols
  alone. It SHALL resolve `F()` to the function of the same folder and package clause, and
  `pkg.F()` through the imports of the file, the module line of the nearest `go.mod` and
  the folder below it.
- The engine SHALL resolve a Go method call `x.M()` only when `x` is the receiver, a
  parameter or a local variable whose declaration in the same function writes a type of
  its package that is no interface: `Pump`, `*Pump`, `Pump{}`, `&Pump{}` or `new(Pump)`.
  Reading a type that the same function writes is no type resolution (FR-099-CON-2).
- The engine SHALL report every other Go call as unresolved: one through an interface, a
  function value or a dot import, of a promoted method, through a name that an inner
  declaration shadows, into another module, and one outside every function declaration,
  which has no symbol as its caller.
- The engine SHALL return a symbol no more than once during caller following,
  including when the call graph contains a cycle.
- The engine SHALL add tests verifying each reached caller's implemented ids
  to the selection with the full call path in each reason chain.
- The engine SHALL add tests selected by caller following without removing
  tests selected by another rule.
- The caller-search result SHALL list unresolved call sites encountered during
  traversal.
- When the callees of a file that hold other calls are longer than 1 MiB in total,
  the engine SHALL list those beyond it as `...` and their last name.
- The engine SHALL mark caller-search results as truncated when further caller
  edges remain beyond the supplied depth limit.
- When the engine analyzes a dependency revision move, it SHALL compare the
  supplied source snapshots and report changed upstream files and extracted
  items.
- The engine SHALL report local files that refer to those upstream changes and
  tests selected through those local references.
- Dependency-move analysis SHALL select Rust tests only.
- When dependency-move analysis selects a test, the engine SHALL include the
  upstream-to-local-to-test reason chain.
- Each dependency-move reason row SHALL include the Rust test-runner filter
  for its test.
- The engine SHALL list unmatched upstream files or items as uncovered.
- The engine SHALL identify each unavailable upstream revision or source
  snapshot in the report.
- The engine SHALL NOT imply that no local tests are affected when an upstream
  revision or source snapshot is unavailable.
- Given the same base and head trees, change, traceability model, available
  specifications, and caller-search depth, the engine SHALL produce the same
  report and ordering.
- The engine SHALL NOT include wall-clock time, temporary paths, or
  host-specific values in that report.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-099-CON-1 | Impact selection SHALL be additive. | Design | Inspection |
| FR-099-CON-2 | The engine SHALL inspect source snapshots without building, executing, or type-resolving the changed project. | Design | Inspection |
| FR-099-CON-3 | The engine SHALL read `implements` and `verifies` relations from the existing binder. | Design | Inspection |
| FR-099-CON-4 | The engine SHALL NOT define or match another trace-marker grammar. | Design | grammar-based-fuzzing |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-099-AC-1 | Given readable base and head revisions, the report maps changed lines on both sides to the containing symbols, includes enclosing containers, and reports deleted base-side and added head-side symbols. An unavailable revision is an explicit error, not an empty report. | Test |
| FR-099-AC-2 | Every changed line outside an extracted symbol is returned as an unmapped-change record with repository-relative path, revision side, and line range. A blank line is not, unless it is in a string or a comment, directly below a comment, or after a continued line. | Test |
| FR-099-AC-3 | Every test symbol added or edited by the diff is selected with a direct-change reason and, for a Rust test, a Rust test-runner filter; a deleted test is not selected. A test that only loses lines, its tag included, is selected too. | Test |
| FR-099-AC-4 | For a changed symbol implementing an exact id, the report selects every test verifying that id and lists every other symbol implementing it. A test or symbol with only a different id is not included by this rule. | Test |
| FR-099-AC-5 | Every selected test and related symbol carries a complete reason chain from a changed path and line range through the relevant symbol and exact relation id; a directly edited test carries its direct-change chain. | Test |
| FR-099-AC-6 | Requirement-level ids match only the same normalized requirement-level id and do not expand to criterion ids; criterion ids match only the same normalized criterion id; repository-prefixed ids remain distinct from local ids. | Test |
| FR-099-AC-7 | A changed production symbol with no bound relation is reported as unlinked. An id that is absent from supplied specs, a spec that is unavailable, and a source marker that fails to bind produce distinct findings; a path-qualified non-binding Rust attribute is not reported as a successful implementation link. Each such finding names its changed symbol and revision side. | Test |
| FR-099-AC-8 | When extraction, traceability forms, or a referenced specification are unavailable, the affected files or ids are identified as unavailable or unverifiable, and the report does not claim an empty selection or unaffected tests. A criterion id of an unavailable requirement is unverifiable; a criterion that a read requirement does not state fails to resolve. An unavailable entry that begins with an artifact id, as the file name of an unread page does (`FR-902-some-title`), makes that id and its criteria unverifiable unless the id is also available. A criterion absent from both lists, whose requirement id is in both, fails to resolve. | Test |
| FR-099-AC-9 | For Rust, caller following resolves only statically named paths that exactly match one extracted Rust symbol path; dynamic, ambiguous, aliased, or unmatched calls are unresolved. Following stops at its finite depth, returns only nearest linked callers once even in a cycle, adds their verified tests without removing earlier selections, reports unresolved call sites, and marks depth truncation when more caller edges remain. | Test |
| FR-099-AC-10 | A dependency revision change reports changed upstream files and extracted items, local references, selected tests with upstream-to-local-to-test reason chains and a Rust test-runner filter, and every unmatched upstream change as uncovered. An unavailable upstream tree is not reported as having no impact. Only Rust tests are selected, also when a test in another language names the changed item. | Test |
| FR-099-AC-11 | Identical analysis inputs produce byte-identical report output and stable result ordering, without timestamps, temporary paths, or host-specific values. | Test |
| FR-099-AC-12 | For a changed `.ts`, `.tsx` or `.py` file, the report gives changed symbols on both sides, directly edited tests, tests verifying an exact id that changed code implements, and other code implementing it, also when the changed code and the test are in different covered languages. A line outside every declared symbol is an unmapped change, not a change of the whole file. | Test |
| FR-099-AC-13 | Given a test added in TypeScript, Python or Rust with a tag that names no requirement in the supplied specification, the report has an unresolved-id finding with the id, path, test and head side; the same test with an existing id has no tag finding. The same holds for an `implements` tag in TypeScript and Python. A change of the tag line alone is checked too. A wrong tag that the change removes from a test is not a finding. | Test |
| FR-099-AC-14 | In TypeScript and Python, a changed production symbol without a link is unlinked, a decorator or wrapper that carries an id and does not bind is non-binding, and neither a test suite nor a helper inside a test is reported as unlinked. A token such as `UTF-8` is not reported as an unresolved id. | Test |
| FR-099-AC-15 | A selected Python test has a pytest node id and a selected TypeScript test has an escaped title pattern in which computed parts are wildcards; each filter names its kind. A test with no expressible filter says so and has no filter. No test outside Rust has a Rust filter. | Test |
| FR-099-AC-16 | Given a caller-search depth and a changed unlinked TypeScript or Python function, the caller-search result for that function says that its language is not searched, and the report is incomplete. A Rust call is never resolved to a symbol of another language. | Test |
| FR-099-AC-17 | Each changed file has a status for each revision side that holds it, also for a side without changed lines, and a side without the file is reported when the change has no lines. An uncovered language, a language left out of the build, a file that cannot be parsed, a file with a tolerated syntax error, inside a linkage guard too, or an unread definition, a changed path without supplied source, and a language without a declared `verifies` form are each told apart from an analyzed file, and each makes the report incomplete when tests or tags could be missed. A build without one language still selects tests in the others. | Test |
| FR-099-AC-18 | In a build with the extractor of its language, a changed C or C++ file, headers included, gives changed symbols, directly edited tests, tests verifying an exact id that changed code implements, other code implementing it, and unlinked symbols. A `.h` read as C++ is reported as C++ and binds the C++ tag forms. A changed header selects the tests of an id that it implements when no source file changed. Code that a literal `#if 0` disables gives no symbol, test or tag finding. A fixture, a CppUTest group, a Unity `main` and a namespace are not reported as unlinked. | Test |
| FR-099-AC-19 | Given a C or C++ test or production symbol with a comment tag that names no requirement in the supplied specification, the report has an unresolved-id finding; the same symbol with an existing id has no tag finding. This holds for GoogleTest `TEST` and `TEST_F` and for a registered Unity test. A wrong id beside a valid one is a finding, and an id that a comment only refers to is not. | Test |
| FR-099-AC-20 | In a build without the C or the C++ extractor, a changed file of that language has the status that its language is not in this build, the report names the language as unavailable, and the report is incomplete. | Test |
| FR-099-AC-21 | A selected GoogleTest `TEST` or `TEST_F` has the filter `<suite>.<name>`; a parameterized or typed one has a pattern that matches each of its instances; a disabled one has a filter of a separate kind. A CppUTest test has the arguments that select it by group and name. A Unity test says that it has no filter. The caller-search result of a C or C++ symbol says that its language is not searched. | Test |
| FR-099-AC-22 | Caller following needs memory in proportion to the source and to the symbol paths, however its calls and scopes nest: 15,000 generic callees inside one another, 20,000 chained calls, and 500 calls below 1,000 nested modules. The callees of a file that hold another call, taken from the last call on, are kept up to 1 MiB in total. A callee beyond that is unresolved, is listed as `...` and its last name, and keeps its line. | Test |
| FR-099-AC-23 | A test tag for a looked-up id that is not read makes the report incomplete and is named, in an unchanged file too: on a C++ test with a syntax error, on a TypeScript test with a computed title, on a Python class or module, on a Unity function without a supplied runner, in a language without a declared `verifies` form, and in any uncovered file whose kind is not exempt. A generated JavaScript file (FR-051-AC-95) makes the report incomplete, and is named, only when it changed or when it names a looked-up id. A tag that binds, an id used as data, and an id in a document are not named. A C file that does not include `unity_fixture.h` and writes a body under `TEST`, `IGNORE_TEST`, `TEST_SETUP`, `TEST_TEAR_DOWN` or `TEST_GROUP_RUNNER` is reported as unavailable, in an unchanged file too. | Test |
| FR-099-AC-24 | A Unity function that a supplied file registers, in another file or in a helper of `main`, is a test: it is selected by its id and its wrong id is a finding. A repository with separate runner files gives a complete selection for an unrelated change. A changed Unity hook selects the tests of its program. A file that defines or undefines a registration macro registers nothing and is reported. | Test |
| FR-099-AC-25 | A selection is complete only when the change was read in full, each changed line has an outcome and each test tag for a looked-up id was read. A changed constant in a C++ namespace is an unmapped change. A changed hook, helper or fixture of a suite selects the tests found for the suite and for the suites based on it, and no others, and gives a shared-test-code finding unless the suite is a `describe` block that shows all its tests. A test that shares its line with an unread test leaves the line open. A computed title, a loop, a call of a helper, an aliased fixture and a removed registration each give that finding. An edit in the body of a test or of a linked function still gives a complete selection. The tests of a suite are searched once for all its changed lines, and not for a change inside a test. | Test |
| FR-099-AC-26 | A changed Ada file (`.ads`, `.adb`) has the status `uncovered_language` and the language `ada`, so an empty result for it is not read as nothing found | Test |
| FR-099-AC-27 | In a build with `csharp-symbols`, a changed `.cs` file gives changed symbols, directly edited tests, tests verifying an exact id that changed code implements, other code implementing it, unlinked symbols, and an unresolved-id finding for a wrong id in an attribute. A namespace and a type that holds tests are not reported as unlinked. A namespace is not a suite, so production code beside a test in it is reported. A changed test of a class that is abstract or an interface, that another class names as a base or that an alias stands for gives the shared-test-code finding. A selected test has the filter `FullyQualifiedName~<class>.<method>` for `dotnet test`, which can match further tests; a test of such a class, or of a fixture with arguments, has `FullyQualifiedName~.<method>`, because its full name does not hold `<class>.<method>`; a test of another generic class says that it has no filter. A file with an `unread-branch` warning (FR-051-AC-98) is partly analyzed, and the report is incomplete. In a build without the feature the file has the status that its language is not in this build | Test |
| FR-099-AC-28 | In a build with `java-symbols`, a changed `.java` file gives changed symbols, directly edited tests, tests verifying an exact id that changed code implements, other code implementing it, unlinked symbols, and an unresolved-id finding for a wrong id in an annotation. A type that holds tests is not reported as unlinked, and a changed helper of a test class selects the tests of the classes that extend it. A selected test has the filter kind `java_method` and the filter `<package>.<class>#<method>`, the value of `-Dtest` of Maven Surefire, where `$` joins a nested class to the class around it. A test of an abstract class or an interface, or of a type nested in one at any depth, runs only in the classes based on it and says that it has no filter. An edited test of such a type, or of one that another class extends or implements, also through a type around it, gives the shared-test-code finding of AC-25, since other classes can run it too. In a build without the feature the file has the status that its language is not in this build | Test |
| FR-099-AC-29 | In a build with `c-symbols`, a test of the Unity fixture extension (FR-051-AC-104) is selected by the id it verifies, under the name `<group>.<name>`, and says that it has no filter; a wrong id in its tag is a finding. A changed `TEST_SETUP`, `TEST_TEAR_DOWN` or `TEST_GROUP_RUNNER` selects the tests of its group, in other files too, gives the shared-test-code finding and is not reported as unlinked. A changed `TEST_GROUP` line is an unmapped change. A fixture macro that is not counted makes its changed file partly analyzed | Test |
| FR-099-AC-30 | In a build with `go-symbols`, a changed `.go` file gives changed symbols, directly edited tests, tests verifying an exact id that changed code implements, other code implementing it, unlinked symbols, and an unresolved-id finding for a wrong id in an `//ix:implements` directive or in a marker call. A changed `var` or `const` is an unmapped change. Two `init` functions of a file are told apart by line. A generated Go file (`// Code generated ... DO NOT EDIT.` before its package clause) is analyzed, its symbols are never reported as unlinked, and its tests are selected as others are. Its unmapped lines stay unmapped, and with a caller-search depth the linked callers of a changed function of it are found and their tests selected. A `.go` file that FR-051-AC-110 removes from the source is not analyzed and names that reason. In a build without the feature the file has the status that its language is not in this build | Test |
| FR-099-AC-31 | A selected Go test has the filter kind `go_test` and the arguments of `go test` that run it: package folder and `-run`, `-bench` for a benchmark, `-run` for a fuzz target. With a module below the repository root, or with two modules, `-C` names the module. A test file under `//go:build integration` has `-tags=integration`, one under `a \|\| b` has `-tags=a`, and one under `go1.24` in a module of Go 1.25 needs no tag. A file under `linux`, `!cgo && race` or `go1.99`, one named `x_windows_test.go`, and one under `a && !a` have no filter, and the report names the term that prevents it. A test below no `go.mod` has no filter | Test |
| FR-099-AC-32 | Given a caller-search depth and a changed unlinked Go function or method, the linked callers are found through `F()` in the same package, `pkg.F()` in another package of the module, and `x.M()` on a receiver, a parameter and a local variable with a written type, and their tests are selected with the call path. The same call in another package of the same folder (`foo_test`), a call through an interface, a function value, a dot import, a promoted method or a shadowed name, a call into another module and a call outside every function declaration (in a `var` initializer or a function literal in one) resolve to nothing and are listed as unresolved. A Go call is never resolved to a symbol of another language | Test |

> **CR note (PLAT-2550, 2026-12-24):** Unavailable ids were matched exactly, so a link to
> a criterion of an unread page was reported as an id that no specification has. AC-8 now
> states how such a criterion is reported.

> **CR note (PLAT-2981, 2026-12-24):** A test of the Unity fixture extension was
> never selected, because the C grammar does not follow `TEST(group, name)` and
> nothing of the file was read. Extraction now reads the macros of `unity_fixture.h`
> (FR-051-AC-104). AC-29 is new, and AC-23 states the case that stays unavailable.

> **CR note (PLAT-2651, 2026-12-24):** AC-30 to AC-32 are new. Go was uncovered. Caller
> following was for Rust only; Go names the package of a call in the source, so its plain
> calls resolve without types, and a method call does when the function itself writes the
> type of the variable. The engine needs the `go.mod` files, so they are an input.

> **CR note (PLAT-1667, 2026-12-23):** Plain JavaScript was uncovered. It is now
> read by the TypeScript adapter (FR-051-AC-94), so it is covered as TypeScript.

## Dependencies

- **Upstream**: [FR-062](./FR-062-implements-relation.md) supplies the
  requirement-to-production-code relation; [FR-077](./FR-077-trace-search-index.md)
  supplies exact forward and inverse lookup over the existing relations and
  mentions; [FR-051](./FR-051-source-symbol-extraction.md) supplies the
  symbols and source spans of each covered language.
- **Downstream**: the quire-cli impact command presents this report; the
  engine and CLI contracts are specified separately.
