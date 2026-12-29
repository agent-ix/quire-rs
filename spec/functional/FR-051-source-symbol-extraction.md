---
id: FR-051
title: "Source Symbol Extraction with Relations"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-017"
    type: "implements"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-045"
    type: "references"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-016"
    type: "references"
---
# FR-051: Source Symbol Extraction with Relations

## Description

`quire-rs` SHALL ship a deterministic **source-symbol extractor**: given a
source tree, it returns the tree's symbols with stable identities and typed
**relations**, so the same extraction feeds three consumers — the coverage
rollup ([FR-050](./FR-050-declarative-coverage-computation.md)), semantic
review, and knowledge-graph ingestion.

## Symbols

The extractor SHALL extract, per file, the symbols visible at syntax level:
functions, test functions, entry points (shell, below), and containers (Rust `struct`/`enum`/`trait`/`mod`,
Python classes and modules, TypeScript classes and modules, C structs, unions and enums, C++ classes, structs,
unions, enums and namespaces, and the types of C#, Java and Go). Each symbol SHALL
carry a **stable identity** composed of language, repo-relative file path,
qualified symbol path, and kind. Symbol identity SHALL NOT incorporate line
numbers, byte offsets, or formatting, so reformatting a file leaves every
identity unchanged; the current line number SHALL be carried as a non-identity
attribute. Record ids SHALL be the identity itself, per the
[FR-045](./FR-045-filament-core-extraction-engine.md) record-id convention.

## Source walk

Which files the extractor reads SHALL NOT depend on the machine it runs on. The walk under
a code root SHALL apply exactly these rules, in this order; a path removed by an earlier rule
is never judged by a later one:

1. **Non-configurable prunes.** The document root (a symlinked document root such as
   `spec -> real_spec` included, as it resolves) and a cookiecutter template tree
   (`{{...}}`, whose placeholder ids must never bind) are not walked. Source files under a
   template tree remain counted in `excluded_source_files`
   ([FR-050](./FR-050-declarative-coverage-computation.md)-AC-24).
2. **Hidden entries** (a name starting with `.`), directories and files alike, are not source.
3. **Repository ignore exclusions.** Entries matched by a `.gitignore` or `.ignore` file at
   or under the code root are not source, with or without a `.git` directory. An ignore file
   above the code root, a user-global ignore file and `.git/info/exclude` are never
   consulted, so where a tree sits on disk, including beneath an unrelated repository, never
   changes the result. The boundary is exactly the existing code root; the extraction takes
   no further input. Removed files are counted in `ignored_source_files` (FR-050-AC-69).
4. **Declared `source_exclude`** (FR-050-AC-22) removes matching files, symlinks included.
   A `.go` file that the `go` command ignores by its folder or name (AC-110) is removed too,
   without a declaration, a symlink included. Both are counted in `excluded_source_files`.
5. **Symlink reporting.** A path that survives rules 1-4 and is a symlink, recognised from
   its own link metadata alone and never from its target, is never followed or read and is
   reported (AC-54). A dangling link, a link to a file and a link to a directory are one
   case. A path removed by an earlier rule is not also reported as a symlink.

Only languages the extractor supports (Rust, Python, TypeScript with JavaScript (AC-94), C, C++, C#, Java, Go, Ada, shell, QSL) are in scope:
an unsupported extension is not reported file by file, and a supported language the build
cannot read is recorded as unavailable (AC-29). What rule 3 removes is made visible in
aggregate (AC-55); what rule 4 removes is reported per path.

## Language adapters

> **CR note (agent-ix/quire-rs#407, 2026-09-06):** Python `test_` methods
> on a class with a direct `unittest.TestCase` base are evidence regardless
> of the class name. The bounded static forms are a single-line top-level class header
> referencing a preceding module-level `import unittest` (with optional alias),
> or `from unittest import TestCase` (with optional alias). Comma-separated
> imports and bases retain those same exact identities. Unrelated imports,
> including dotted imports that rebind their first component, invalidate a
> previous identity. An unaliased `import unittest.mock` retains the unittest
> root; an alias for that submodule does not become an alias for unittest.
> Similarly named bases, helper methods, nested helper functions, and ordinary classes do not gain
> evidence status. A simple single-name top-level assignment, deletion, import,
> or class/function declaration replacing a binding removes its imported identity.
> Dynamic factories, wildcard imports, local imports, multi-line import/base
> declarations, and transitive inheritance resolution are not inferred.
> Base matching stops at the class suite's colon or a comment: a TestCase
> spelling in comment text or class-body data never establishes inheritance.
> Existing pytest naming rules are unchanged. This repairs an under-reading
> rule, not the authored tests: native unittest runs four controlled methods
> that the old adapter reports as zero candidates. The corpus banks both
> spellings and sibling non-test controls (TC-1803).
> Authority: [Python unittest loading](https://docs.python.org/3/library/unittest.html#unittest.TestLoader.loadTestsFromTestCase).

The extractor SHALL ship per-language adapters for Rust, Python,
TypeScript, C, C++, C#, Java, Go, Ada and shell, each behind its own Cargo feature (`rust-symbols`,
`python-symbols`, `typescript-symbols`, `c-symbols`, `cpp-symbols`, `csharp-symbols`, `java-symbols`, `go-symbols`, `ada-symbols`,
`shell-symbols`); a build without a feature SHALL record that language as
unavailable when the tree holds source in it, and every consumer of the
extraction SHALL refuse rather than report on a tree it only partly read
(AC-29, AC-30). Each adapter SHALL parse its file to a syntax tree with that
language's grammar and SHALL read every symbol, span and container relation
from the tree's nodes. Adapters SHALL read the source text of the analysed
tree alone: no build of it, no type resolution, no installation of its
dependencies. A file is **unparseable** where the tree the grammar yields
carries an error over the file's declaration structure — the term CON-2 and
AC-9 rest on, stated because a grammar returns a tree for every input, so the
trigger is a property of the tree rather than the absence of one. The
per-file diagnostic SHALL name the file and the line the error sits at, so a
reader is told where to look rather than that something somewhere failed.
Adapters SHALL classify test
functions by each language's convention: Rust functions under a `#[test]`-family
attribute, Python `test_`-prefixed functions and test-class methods, and
TypeScript `test(...)`/`it(...)` registrations (the registered title is the
symbol's qualified name). A TypeScript `describe(...)`/`suite(...)` registration
is a **container**, not a test: it groups tests rather than being one, and it is
the scope the registrations inside it are parented to. If an adapter cannot
parse a file, then the extractor SHALL emit a per-file diagnostic, skip the
file, and continue. Every grammar reaches the extractor through the single
tree-sitter boundary crate `quire-code-extraction`
(`scripts/audits/check_tree_sitter_boundary.sh`): the shell adapter SHALL
parse with the `tree-sitter-bash` grammar, enabled by a `bash` feature of
`quire-code-parse` (in `quire-code-rs`) that `quire-code-extraction`
forwards under the `shell-symbols` feature, as the other three adapters are.

### Shell adapter (CR-213, PLAT-362)

The extractor SHALL read a file whose extension is `.sh` through the shell
adapter and report it as language `shell`; no other spelling (`.bash`, an
extension-less file with a `#!` line) is read. Shell has no attribute syntax,
so its tag channel is the `#` comment, read from the syntax tree's comment
nodes. The adapter SHALL mint two kinds of symbol:

- a **function** symbol for every `function_definition` node the grammar
  yields, whatever the spelling (`name() { … }`, `function name { … }`,
  `function name() { … }`, `{` on a following line, a subshell or other compound
  body, a name containing `-`, `.` or `:`), whose qualified name is the
  function's own name. Shell functions are global, so a definition nested in
  another function's body is named by its own name alone;
- one **`entry_point`** symbol for **every** `.sh` file, spanning the whole file
  and named `entry_point` (the whole-file precedent of the Rust `fuzz_target`
  symbol). The extractor SHALL mint it without consulting module data, so the
  candidate population does not depend on declared patterns (AC-19) and the
  symbol table is the same with or without a module (AC-23).

An `entry_point` is evidence: it binds `verifies` ids, and it does not carry
`implements` (the FR-062 complement rule). A shell function is production: it
binds no `verifies`, and carries `implements` only through a `language: shell`
form the module declares in `trace_tags.implements`. Whether an `entry_point`
is **eligible** to bind is decided at the binding stage by the module's
`entry_paths` globs (AC-38, AC-39), not at extraction.

> **CR-213 note (2026-11-08, PLAT-362):** two clarifications. First, the
> function symbol is minted for every `function_definition` node the grammar
> yields *except* one inside a command substitution (`$( )` or backticks): that
> definition lives in a subshell and is not a global function, and AC-36 lists
> the substitution among the places a definition-shaped line mints nothing.
> Second, shell symbols are **excluded from the binding census of AC-19**:
> the `entry_point` is minted for every `.sh` file regardless of any declared
> pattern, so counting it would report every unglobbed script as an unbound
> candidate and fire `no-symbol-bound` on repositories that declare no shell
> form. A shell marker that binds nothing is reported by AC-44 instead.

## Trace-tag grammar

The extractor SHALL bind symbols to spec trace ids via a **trace-tag grammar**
declared as module data in the `traceability:` model
([FR-050](./FR-050-declarative-coverage-computation.md)) — the engine SHALL
carry no hardcoded tag forms.

**Framework-native markers are the canonical trace form.** A canonical marker
is a per-language, statically parseable construct attached to the test symbol
that carries one or more trace ids; the exact names and syntax are
module-declared data, with these forms as the intended ISO declaration
(a follow-up change in `spec-artifacts-iso`):

- Python — a pytest marker: `@pytest.mark.trace("FR-007-AC-01", "TC-041")`;
- Rust — a no-op proc-macro attribute from a lightweight support crate:
  `#[trace("FR-007-AC-01")]`;
- TypeScript — a vitest/jest helper or tag-metadata form:
  `trace("FR-007-AC-01")` wrapping the registration or called in it;
- shell — a `#` comment (`# trace: FR-007-AC-01`) in the tag channel of AC-40,
  declared as a `markers` entry with `language: shell` and `syntax: comment`.
  Shell has no attribute syntax, so a comment is the only construct a canonical
  shell marker can be; it is canonical because the module declares its form and
  the extractor reads it from the syntax tree's comment nodes, not because of
  where it sits on the page. It is a marker form, so FR-051-CON-3 does not
  retire it.
- Go — a call in the body of the test: `ixtrace.Verifies(t, "FR-007-AC-01")` (AC-107).

The extractor SHALL read markers **statically** from the syntax tree — the
decorator, attribute and call-argument nodes (and, for shell, the comment
nodes) the tree attaches to the test symbol's declaration — so a marker binds by its attachment rather than by its
position on the page, and coverage never requires a runtime. Marker text in a
comment, a string or data is not a marker (AC-76), unless the module declares the
comment itself as the form (AC-78). Runtime
queryability (running all tests for an FR, tagging JUnit reports) is a stated
benefit of the marker form, not a requirement of this FR.
Each trace id attached by a marker SHALL mint one `verifies` relation from the
test symbol to that id; a trace id attached more than once to one symbol
(repeated marker) SHALL mint one relation and a diagnostic, per the FR-045
edge-dedup convention. **A `verifies` relation is minted only from a marker
form.** Text that is not a marker form binds no `verifies` relation, and a
`verifies` relation carries no field recording how it was written. The
`implements` relation keeps its own declared textual forms
([FR-062](./FR-062-implements-relation.md)); this paragraph does not touch them.

### Advisory: an id-shaped token outside a marker

One advisory pattern, the generic id-shaped-token detection that already feeds
`unmatched_tags` and `mentions`, finds an id-shaped token (`FR-007-AC-01`,
`TC-041`) of a kind the corpus mints (`CR-215`, `PLAT-847` and a bare `AC-3` are
not trace ids and are not reported) in the comment or docstring block attached to a declaration. It is
detection only: it reconstructs no id, is not specialised per language, and
produces no binding and no rewrite. For **every** occurrence, from the first
release carrying it and whether or not any other form also bound that id, it
emits one warning naming `file:line` and the canonical text to write, rendered
from the loaded module's declared marker `template` for that file's language
(AC-49). The warnings are the worklist for a repository that has not yet
written markers; the work is done when they stop. A token counts only when its **kind** — the leading alphabetic prefix, compared without case (`FR` for `FR-007-AC-1`) — is the kind of at least one id the loaded corpus's declared trace targets minted; when the corpus minted no id, no kind is declared and every id-shaped token counts (CR-215).

## Outputs

The extractor SHALL emit each symbol and relation as records aligned with the
Filament extraction contract ([FR-045](./FR-045-filament-core-extraction-engine.md)):
symbols as graph-node records and relations as graph-edge records
(`verifies` symbol→trace-id, `defined_in` symbol→file, `contains`
container→member), with `ref` values normalized under the caller-supplied
org/repo per FR-045-CON-4, so filament-core can ingest the symbol graph
through its existing pipeline. The extractor SHALL also expose the compact
in-process form [FR-050](./FR-050-declarative-coverage-computation.md)
consumes. Repeated extraction over an identical tree SHALL produce
byte-identical JSON ordering and stable record ids.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-051-CON-1 | The extractor SHALL classify syntax from a syntax tree that a grammar-driven parser library produces over the source text, and performs no network I/O, no service I/O, no execution of extracted code, no compilation of the analysed tree, no dependency installation, and no type resolution. This holds for every adapter except the QSL adapter, shell included (the `tree-sitter-bash` grammar), and the shell adapter never executes or sources the script it reads. The QSL adapter (FR-094) reads declaration heads line by line, uses no syntax-tree library, and performs no I/O, execution, compilation or type resolution either. | Architecture | Test |
| FR-051-CON-2 | Adapters SHALL degrade per file: one unparseable file never aborts the tree extraction. | Operational | Test |
| FR-051-CON-3 | Only marker forms bind a `verifies` relation: the `verifies` binding path, the `VerifiesRelation` and symbol-graph types, the `trace_tags.markers` schema and the binding census SHALL carry no field, variant, list, template, branch or compatibility path for any other trace-text form (CR-215, PLAT-847). A comment that a module declares as its marker (AC-42, AC-61, AC-78) is a marker form. The `trace_tags.implements` textual forms of FR-062 are outside this constraint. | Architecture | Inspection |
| FR-051-CON-4 | The order of work that removes non-marker binding is a precondition of the change, not a follow-up: first, every symbol that binds only through a non-marker form is retagged with its canonical marker (the `quire-rs` symbols first, then `quire-cli`, then `quoin`); second, the module `trace_tags` entries that declare non-marker forms are removed from `spec-artifacts-process` in a cross-repo change, and that module release precedes the engine release that deletes the binding machinery or ships with it, because the new engine rejects an undeclared `trace_tags` key (AC-43) and so could not load a module that still carries them, while an earlier engine loads a module without them; third, the binding machinery is deleted. The per-repository coverage delta (rows backed before and after, for every repository retagged, and the symbols that were tagged only through their name, which the change leaves unbacked and unreported) is measured and published with the change, stating that the numbers moved because the evidence standard changed and not because tests were lost (CR-215). | Operational | Inspection |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-051-AC-1 | Each adapter extracts functions, test functions, and containers from a fixture tree (the shell adapter: functions and the `entry_point`), and each symbol carries language, repo-relative path, qualified path, kind, and a line attribute. | Test |
| FR-051-AC-2 | Reformatting a fixture file (whitespace and line-number changes only) leaves every symbol id unchanged; renaming a symbol changes only that symbol's id. | Test |
| FR-051-AC-3 | Rust `#[test]`-family functions, Python `test_` functions and direct imported unittest.TestCase methods in the bounded forms above, and TypeScript `test`/`it` registrations classify as test symbols; sibling non-test symbols do not. **Since CR-187:** TypeScript `xtest`/`xit` base names classify as test symbols exactly as `test`/`it` do (they mint with `ignored: true`, FR-051-AC-27) — no new registration shape, only the admitted base-name set widens. | Test |
| FR-051-AC-4 | Each canonical marker form binds statically: a Python `@pytest.mark.trace(...)` decorator, a Rust `#[trace(...)]` attribute, and a TypeScript `trace(...)` helper each mint one `verifies` relation per attached trace id, with no code executed. | Test |
| FR-051-AC-5 | Marker and tag forms are module data: a fixture model declaring different marker names/patterns binds by its own declaration, and with no declared forms the extractor mints zero `verifies` relations. | Test |
| FR-051-AC-6 | A trace id attached more than once to one symbol (repeated marker) mints one `verifies` relation and one diagnostic. | Test |
| FR-051-AC-7 | The emitted records match the FR-045 graph-record shapes with normalized `ref` values, and filament-core ingestion fixtures accept them unchanged. | Test |
| FR-051-AC-8 | `defined_in` edges link every symbol to its file and `contains` edges link containers to members, deterministically ordered. | Test |
| FR-051-AC-9 | An unparseable fixture file yields a per-file diagnostic naming that file and the line the error sits at, while the rest of the tree extracts normally. | Test |
| FR-051-AC-10 | Repeated extraction over an identical fixture tree, at pinned grammar versions (`tree-sitter-rust`/`tree-sitter-python`/`tree-sitter-typescript`/`tree-sitter-bash`/`tree-sitter-c`/`tree-sitter-cpp`, locked in `Cargo.lock`) and a fixed Cargo feature set (`rust-symbols`/`python-symbols`/`typescript-symbols`/`shell-symbols`/`c-symbols`/`cpp-symbols`, which change whether those adapters extract), emits byte-identical JSON and identical record ids. | Test |
| FR-051-AC-11 | Only a marker form binds (CR-215, PLAT-847): a fixture whose tests carry a bare id in a docstring, a doc comment or a line comment, a `Trace:` line, or an id in the test's own name, and no marker, mints zero `verifies` relations and backs no row, in every language; the same tests with a marker bind. A `verifies` relation carries its symbol, trace id, form, path and line and no provenance field, the symbol graph carries no rewrite list, and the binding census carries no field for a non-marker form. | Test |
| FR-051-AC-12 | Comment recognition is string-aware, and template-literal state carries across lines: a `//` or `/*` inside a string or template literal is content, not a comment opener, whether it sits on the literal's opening line or a continuation line. | Test |
| FR-051-AC-13 | A declaration whose signature spans lines binds tags in its docstring: a `def` wrapped by a formatter has the same span as the unwrapped form. | Test |
| FR-051-AC-14 | One reading of a file decides what is code in it, and every consumer reads that one answer — whether the file is accepted at all, and the span a symbol ends at — so two consumers of the same file never disagree about whether a given byte is code, a comment, or the inside of a string. A comment trailing on the same line as the statement before a declaration is that statement's own trailing note, not the following declaration's leading annotation (PLAT-882). A leading comment reaches a TypeScript registration through an `await` wrapper the same as without one — `await` is not a boundary a leading annotation search stops at (PLAT-882). | Test |
| FR-051-AC-15 | The Rust adapter reads raw strings, lifetimes, character literals and nested block comments as the language defines them, so a brace or a quote inside any of them is content: the file is accepted and yields its symbols. String state carries across lines: a raw string or an ordinary string opened on one line keeps its interior as content on the lines that follow, until its own closing delimiter — for a raw string, the matching hash count — so a `//`, a brace or a quote is content whether it sits on the literal's opening line or a continuation line, and code after the closer is code again. | Test |
| FR-051-AC-16 | A marker form mints one `verifies` relation per trace id its match carries, so a marker naming several ids binds every id rather than only the first, with irregular spacing and a trailing comma yielding the ids and never an empty one. | Test |
| FR-051-AC-17 | A Rust benchmark — an attribute-marked one, or a function a `criterion_group!` registers in either invocation form, whether or not the registration line carries a trailing comment — classifies as a benchmark symbol, and a `fuzz_target!` invocation mints one fuzz-target symbol per file whose span is its whole file. Both bind trace ids; a container and a plain function still bind none. Each kind's stable label (`benchmark`, `fuzz_target`) is part of the symbol identity and of the FR-045 record's `kind` field. | Test |
| FR-051-AC-18 | A `test`/`it`/`xtest`/`xit` registration (CR-187 widens this AC's own base-name set to match AC-3's) whose modifier chain is curried (`it.skipIf(cond)(…)`, `it.each([…])(…)`, `xit.each([…])(…)`), whose chain carries whitespace anywhere — before `(`, between curried groups, or before a `.` modifier (PLAT-882) — or whose title literal begins on a later line, registers a test symbol named by that title, with the span and leading block any other registration gets: the tree names a call's own first argument directly, so there is no longer a scan or a window bounding how far down the file that argument may sit (PLAT-882, superseding CR-084's own bounded-scan mechanism — see CR-180). A registration carries a callback as its second argument or it registers nothing: a title held in a variable, an identifier merely beginning with `it`, and a call with no second argument each register nothing rather than something wrong. A title inside a multi-line template literal is out of scope and registers nothing (CR-084). | Test |
| FR-051-AC-19 | Binding reports a per-language census of what it examined: `candidates` counts evidence symbols whose kind admits a trace tag; `tagged` counts candidates whose attached annotation block carries a generic id-shaped token or whose declared form bound; `bound` counts candidates that minted at least one `verifies` relation; and `forms` names every declared marker form consulted. The hard invariant is `bound <= tagged <= candidates`. An unbound candidate carries `unbound_example`; a tagged-but-unbound candidate additionally carries `unmatched_example`, each the deterministic lowest `path:line`. Generic tag detection is independent of the declared grammar and does not inspect the test body. The census counts every id-shaped token, whatever its kind (CR-215): unlike `unmatched_tags` (FR-050-AC-39) and the advisory (AC-49), it is not filtered to the kinds the corpus mints, so `tagged`, `tagged_not_bound` and `unmatched_example` can count a `CR-` or `PLAT-` token that has no `unmatched_tags` record. Counts are symbols rather than relations, containers and production functions are not candidates, rows are language-ordered, and the candidate population does not depend on declared patterns (CR-093, CR-142). | Test |
| FR-051-AC-20 | A Python triple-quoted string is content wherever its delimiter sits: a body opened mid-line (`FIXTURE = """`) is never read as code, and a declaration following an embedded string keeps its true container rather than resuming the scope that was open when the string began. Both delimiter kinds and every string prefix (`f`, `r`, `b`, `rb`, `u`) are recognised as openers; a triple delimiter written inside a single-quoted string, escaped, or after a `#` comment marker opens nothing, and a `#` inside a triple-quoted string ends nothing (CR-115). | Test |
| FR-051-AC-22 | An id-shaped token the advisory finds in the annotation block of a symbol whose kind cannot bind a trace id (a module, a container, a production function) is reported by AC-49 naming the id and the symbol's kind, with no `#[trace(...)]` replacement text, because a `trace` marker on that kind binds nothing (FR-062), except a Rust function that a `fuzz_target!` calls (AC-77), whose marker binds to the fuzz target and which is told the marker as a fuzz target is (AC-49); where the kind is a production function or container the finding names instead the text rendered, as FR-050-AC-62 renders it, from the `template` of the first declared structural `implements` form (`syntax` `rust_attribute`, `python_decorator`, `typescript_decorator` or `typescript_wrapper`) whose `language` is the symbol's own, whose syntax position fits the symbol, and that declares one — `#[implements("FR-007-AC-2")]` for a Rust symbol, `@implements("FR-007-AC-2")` for a Python function, method or class, `@implementing("FR-007-AC-2")` for a TypeScript class or method, and `implementing("FR-007-AC-2")` for a `const`-, `let`- or `var`-bound TypeScript function (FR-062-AC-26); never a textual `implements` form — and where no such form declares a template, or none fits the symbol (a TypeScript `function` declaration), it names the kind alone, as it does for a module. It binds nothing, and no count in the payload moves, so the census `candidates` denominator is unchanged. A canonical marker on such a symbol is not reported: the advisory reads comment and docstring lines, never an attribute or decorator line, so `#[trace("X")]` on a production function yields no finding. Where several symbols span one token the **innermost** is named, because the fix a reader needs is the symbol the token sits on and not the module that contains it; at equal `leading_line` a container loses. A token is reported once however many symbols span it. | Test |
| FR-051-AC-23 | The extracted symbol table is reported on its own surface, as the engine built it: per symbol its path, qualified name, kind, language, declaration line, **declaration column** (CR-187: the 1-based UTF-8 byte column of the declaration's own start, as tree-sitter itself reports it — all four adapters parse through tree-sitter at this head), annotation-block line, end line, container, whether that **kind** can bind a trace id, whether it can carry an `implements` marker, whether AC-27 marks it (or its container) ignored, and — when a module is supplied — the ids it bound. A scanner defect must be sizeable **without reimplementing the scanner**: three ports of `symbols/python.rs` gave 386, 490 and 5,263 lost declarations over one tree, disagreeing precisely where the original is wrong. Binding is reported as **not asked** rather than as zero when no module is supplied, because an unbound run and a repository nobody tagged produce the same empty list. Per-language totals carry both denominators — symbols examined and symbols of a **binding kind** — since a rate over the wrong one reads a tree of containers as untagged. | Test |
| FR-051-AC-24 | String-literal contents are masked before the advisory (AC-49) matches, in **every** language rather than in Rust alone — a trace id a file carries as data is not an authored tag, and reporting it sends a reader to rewrite data. The mask preserves each language's **annotation channel**: comments everywhere, and additionally a Python **docstring**, which is a string literal by syntax. Byte length and line count are preserved so a reported `file:line` is the line in the original. Markers are never masked against: they put ids inside string literals by design. | Test |
| FR-051-AC-21 | A TypeScript `describe(...)` / `suite(...)` registration mints one **container** symbol named by its registered title, spanning its block and its leading annotation block, and the registrations written inside it carry it as their container rather than the file's module — a `describe(` whose `{` falls on a later line (a callback wrapped for width, like any other registration under AC-18) still parents its members to it: the tree, not a same-line text check, decides what is inside a suite's callback (PLAT-882, superseding the pre-tree-sitter scanner's own same-line requirement — see CR-180). A suite does not *name* its members: a registration's qualified name is its own registered title whether or not a suite encloses it, while a class inside a suite still qualifies its own. A suite is a grouping and not evidence, so a trace tag on a suite header mints **no** `verifies` relation and the suite is **not** a `binding_census` candidate — and since `agent-ix/quire-rs#312` that tag is **reported** rather than dropped, under AC-22. The tag naming a test is the declarative form; a tag on the group would make coverage an inference about which test inside is meant, and the report says where the tag is instead of guessing. A registration whose name chain names a suite **anywhere along it** is a suite: `test.describe(...)` and `it.describe.only(...)` classify exactly as `describe(...)` does, because a harness spells its suite as a member of its test namespace and reading only the first identifier gave one construct two classifications (CR-121). `context` is not a suite name. **Since CR-187:** `xdescribe` classifies as a suite base name exactly as `describe`/`suite` do (it mints with `ignored: true`, FR-051-AC-27, inherited by every member the tree still parents to it) — no new container shape, only the admitted base-name set widens. | Test |
| FR-051-AC-25 | A symbol and its trace ids are read from the declaration's own node in the syntax tree, so attachment rather than page position decides them: a Rust test whose attribute block carries `#[test]` in any position, a Rust declaration whose attribute block a formatter has split across lines, a Rust declaration preceded by a block doc comment (`/** ... */`), a Python marker a formatter has wrapped across lines, a marker separated from its `def` by a second wrapped decorator, and a declaration whose signature spans lines each classify and bind exactly as their single-line, adjacent spelling does (`agent-ix/quire-rs#387`, `agent-ix/quire-rs#395`, `agent-ix/quire-rs#459`, `agent-ix/quire-rs#843`). A brace inside a regular-expression literal is content — the ground AC-12 and AC-15 hold for the other literal forms — so a file carrying a `{n,m}` quantifier yields its symbols (`agent-ix/quire-rs#424`). | Test |
| FR-051-AC-26 | Extraction over a fixture tree that has never been compiled and whose declared dependencies are not installed yields that tree's symbols and relations, and the extraction path invokes no compiler, package manager, or build artifact of the analysed tree and resolves no type. | Test |
| FR-051-AC-27 | A test-kind or suite-kind symbol carries `ignored: bool`, true exactly for a **statically decidable** language form (CR-187, PLAT-1077; SR-117 FND-003/FND-004 narrowed this from the first draft): **Rust** — a `#[ignore]` attribute (with or without a reason string), before or after `#[test]`, on any function AC-3 already classifies as a test (which already includes the `#[tokio::test]`/`#[rstest]`/`#[wasm_bindgen_test]` family; no new attribute vocabulary is added for `ignored` itself). **TypeScript** — a `.skip` modifier anywhere in a registration's chain (`it.skip(...)`, `describe.skip(...)`), or a registration whose base name is `xit`/`xtest`/`xdescribe` (AC-3, AC-21). **Python** — `@unittest.skip(...)`/`@pytest.mark.skip(...)` on a function or method, the same decorator at class level on a `unittest.TestCase` subclass or a pytest test class, or a module or test class body carrying `pytestmark = pytest.mark.skip(...)`, alone or in a list or tuple (bare `@pytest.mark.skip` with no call, and the aliased-import forms AC-3's own unittest binding already resolves, count identically). A suite's or class's `ignored` is inherited by every test-kind or suite-kind member nested in it, transitively, via the same `contains` edges AC-8 already emits — a test's own marking is not required when its container is ignored. Inheritance follows the enclosing container at the member's own declaration site, never a qualified-name lookup, because AC-21 lets two TypeScript suites share a title (CR-189). A symbol in any form above **never runs**: it has `ignored: true`. **Never runs**, and so `ignored: true`, also covers: a Rust test under a `cfg` predicate that is false in every test build, however it is nested (AC-113); `#[cfg_attr(P, ignore)]` where `P` is true in every test build; TypeScript `.todo` and `test.fixme`; Python `skipif(True)`, `skipIf(True)` and `skipUnless(False)`, the condition positional or `condition=`, `pytest.mark.skipif` (or `mark.skipif`) with no condition, and `xfail(run=False)` with a literal `True` condition, or `pytest.mark.xfail(run=False)` (or `mark.xfail`) with none (a `skipif` or `xfail(run=False)` written through any other name with no condition is gated, because that name may carry one; with any other condition `xfail(run=False)` is gated, and with a literal `False` one the test runs and marks neither). **Runs only under some condition** sets `gated: true` and leaves `ignored: false`, and `gated` is never true beside `ignored`. This covers the cases of AC-115 and: a Rust test under a `cfg` or `cfg_attr(.., ignore)` predicate that the source does not decide; TypeScript `.skipIf`/`.runIf` (a literal `skipIf(true)` or `runIf(false)` never runs, and `skipIf(false)` or `runIf(true)` restricts nothing); Python `skipif`/`skipIf`/`skipUnless` with any other condition; a Java `@Enabled*`, `@DisabledIf*`, `@DisabledOn*`, `@DisabledFor*` or `@DisabledInNativeImage` annotation on the method or an enclosing class; a C# `SkipWhen`/`SkipUnless`; a Go file with a build constraint. `gated` is carried and serialized as `ignored` is. A plain `xfail` runs and marks neither. A form the extractor does not otherwise classify as a test attribute at all — for example a bare `#[should_panic]` — is out of scope for both the same way it is out of scope for AC-3. A symbol carrying none of these forms, and contained in no such container, has `ignored: false` and `gated: false`. Marking a symbol ignored manufactures no new *relation* or *diagnostic* — a tag on an ignored symbol still binds a `verifies`/`implements` relation exactly as it would on a running one — but it is not silent on *symbols*: `xit`/`xtest`/`xdescribe` are registrations AC-3/AC-21 now mint (where they minted nothing before CR-187), each carrying `ignored: true` from the moment it exists. `ignored` is carried on the FR-051-AC-23 symbol-table record and on `VerifiesRelation`, serialized only when `true` (`skip_serializing_if`), so a payload over a corpus with no ignored symbol — including every existing fixture — stays byte-identical to TC-750's pre-CR-187 baseline. | Test |
| FR-051-AC-28 | A range — two id-shaped tokens joined by a bare `..`, whether same-prefix, differing-prefix, or short-suffix — inside a marker's argument or inside a textual `implements` use (`/// Implements: FR-001..FR-003`, `# Implements: FR-001..FR-003`), binds no id and mints no `verifies`/`implements` relation for any id it names, including its endpoints. One finding is reported per occurrence, in `CoverageReport.diagnostics` under reason `range-in-trace-tag` at FR-057 severity `warning` exactly as FR-050-AC-50 states it, naming the file, the 1-based line the range text sits on, the qualified symbol, and the literal range text verbatim (CR-189); the occurrence contributes to neither `verifies`/`implements` nor the generic id-shaped-token channels (`unmatched_tags`, `mentions`) — the range finding is the only record of it. A marker range used to mint one relation keyed on the whole literal string; that stops, so `verifies`/`implements` counts over a corpus carrying one can change (CR-187, PLAT-1077). Only the range token is inert: a marker that continues past a range (`#[trace("A..B", "C")]`) still binds every other id it names (CR-189). | Test |
| FR-051-AC-29 | A build that has no symbol adapter for a language whose source is in the tree (the `wasm` build drops all four adapter features) records that language as unavailable on the extraction, the symbol graph and the symbol-table report, with no symbols and no per-file diagnostic for those files; a tree with no file in an unavailable language is unaffected. Satisfied only when the unavailability is recorded: a zero-symbol extraction with no unavailable-language fact for a tree holding source the build cannot read fails this criterion (CR-201, PLAT-874). | Test |
| FR-051-AC-30 | Emitting FR-045 graph records from an extraction that records an unavailable language is refused with an error naming the language, not returned as an empty node and edge set (CR-201). | Test |
| FR-051-AC-31 | When two or more symbols extracted from one file share a symbol id, extraction reports one per-file diagnostic per colliding id, reason `symbol-id-collision`, at severity `warning` (as AC-28 does): it is advisory, appears on the symbol-table report with its severity, and never changes an exit code or refuses a result. The diagnostic names the kind, the qualified name, and every colliding declaration by `path:line`, followed by that declaration's `#[cfg(...)]` / `#[cfg_attr(...)]` outer attributes, whitespace-collapsed to one line, where the adapter records them (other attributes are not listed; adapters without such conditions list none). It reports shared identity and does not claim a defect: causes include mutually exclusive `#[cfg]`-gated variants, a Python function defined in both branches of an `if` or a nested helper repeated across scopes, and TypeScript registrations with one title. Rust trait-impl methods do not collide, because their ids are trait-qualified (AC-32; CR-410). Several `init` functions of a Go file share an id and are not reported (AC-105). Symbol ids are unchanged, and a file with no collision yields no such diagnostic (CR-206, PLAT-877). | Test |
| FR-051-AC-32 | A Rust test symbol's `qualified_name` is the `::`-joined chain of its enclosing `mod`, `struct`, `enum`, `trait`, the `impl` scope and an enclosing `fn`, then the function, where the `impl` scope is the target type for an inherent impl (`Type::method`) and `<Type as Trait>` for a trait impl (`<Type as Trait>::method`), with the type and the trait as written, whitespace-normalised, so distinct trait impls on one type never share a name (CR-410, PLAT-1393); neither the crate name nor the file stem appears, and the extractor walks each file from an empty container. For a fixture crate, `quire coverage --json` reports exactly these `(path, qualified_name)` pairs for its four tagged tests: `(tests/x.rs, top_level)` for a top-level test, `(tests/x.rs, inner::nested)` for a test in `mod inner`, `(src/foo/bar.rs, tests::t)` for a test in `mod tests` of the non-root source file `src/foo/bar.rs`, and `(tests/x.rs, param)` for an `#[rstest]` function `param` written with `#[trace]` above `#[rstest]` (the only order `ix-trace-rs` FR-005 supports; the source function, not its generated cases) (CR-211, PLAT-333; `ix://agent-ix/quoin/FR-120`, emitter rule E-2). | Test |
| FR-051-AC-33 | One emitter chain over a fixture crate demonstrates `ix://agent-ix/quoin/FR-120` (E-10) with the `ix-trace-rs` `emit` feature and `ix-trace-run` runner (`ix-trace-rs` FR-005, FR-006): a `#[trace]` marker in source; a run writing JUnit whose `<testcase>` for each of the four tests of FR-051-AC-32 carries `name` and `classname` equal to that test's `qualified_name`, a `file` attribute equal to its `path`, and the `trace` property with its ids; `quoin evidence record` over that file; and an obligation bound by the recorded ids. A **second run** of the same crate, in which one tagged test panics (the test fails when the environment variable `IX_TRACE_E2E_FAIL` is set), records that test as `fail` into a fresh evidence store and binds no obligation. No other test of the fixture carries the panicking test's ids (CR-211, PLAT-333). | Test |
| FR-051-AC-34 | When the extractor reads a tree holding `.sh` files, it opens each `.sh` file and every symbol it mints carries language `shell`; `SourceLanguage::Shell` serializes as `shell`; a `.bash` file and an extension-less file with a `#!/bin/sh` line are not read. | Test |
| FR-051-AC-35 | The shell adapter mints one `function` symbol, named by the function alone and spanning its definition, for each spelling `name() { … }`, `function name { … }` and `function name() { … }`, for a `{` on the line after the header, for a subshell body `name() ( … )`, for a name containing `-`, `.` or `:`, and for a definition nested in another function's body. | Test |
| FR-051-AC-36 | The shell adapter mints no function, and no false unterminated-structure diagnostic, for a definition-shaped line inside a single-quoted, double-quoted, `$'…'`, backtick or `$( )` string, a here-string `<<<`, a heredoc body (`<<EOF`, `<<'EOF'`, `<<-EOF`), a comment, or a `name)` `case` pattern, and for a brace group `{ …; }`, `${x:-}}`, `$(( ))` or CRLF line endings; each real function in the same file is still minted. | Test |
| FR-051-AC-37 | The shell adapter mints exactly one `entry_point` symbol for every `.sh` file, qualified name `entry_point`, spanning the whole file, with and without a module supplied; its kind label `entry_point` is part of the symbol identity and of the FR-045 record `kind`, and the symbol-table report lists it as a kind that binds a trace id and carries no `implements`. | Test |
| FR-051-AC-38 | A shell `entry_point` binds a `verifies` id only when its repo-relative path matches an `entry_paths` glob of a loaded shell marker form; an `entry_point` matching none binds nothing, and a shell function binds no `verifies` whether or not its file matches. | Test |
| FR-051-AC-39 | The `entry_paths` globs use the dialect and compile check of `source_exclude` (FR-050-AC-22) and match a path relative to the code root; the globs of all shell marker forms across all loaded modules are one union; `source_exclude` is applied first, so an excluded `.sh` file mints no symbol; a pattern that does not compile is rejected at module load with an error naming `entry_paths` as the key at fault, and an extraction handed uncompiled globs applies none and reports a diagnostic naming the pattern (FR-050-AC-25). | Test |
| FR-051-AC-40 | A shell function reads its tag channel from the contiguous `#` comment lines immediately above its definition (a blank line ends the block), and an `entry_point` reads its from the file's first run of consecutive `#` comment lines that precedes the first command, skipping a `#!` line and blank lines; a comment after the first command, such as one following `set -euo pipefail`, is not in the header channel. | Test |
| FR-051-AC-41 | Only a syntax-tree comment node opens a shell comment: a `#` inside a quoted string, a heredoc body, `$#`, `${#x}`, `${x#pat}`, or a word (`a#b`, a URL fragment) is content and carries no tag. | Test |
| FR-051-AC-42 | Shell tags are read only through a declared `markers` form with `language: shell` and `syntax: comment`; a shell file under a model that declares no such form mints zero `verifies` relations. | Test |
| FR-051-AC-43 | Module load rejects `syntax: comment` on a form that is not `language: shell`, rejects any undeclared `trace_tags` key, naming it, and rejects `entry_paths` on a form that is not a `language: shell` form in `trace_tags.markers`, each with an error naming the key at fault; a `language: shell` form in `trace_tags.implements` is accepted, and neither carries `entry_paths` nor binds an `entry_point`. | Test |
| FR-051-AC-44 | A declared shell marker that matches in a comment but binds nothing is reported in `CoverageReport.diagnostics`, naming the id, the repo-relative path and the line, with the reason `outside-entry-paths` when it sits in an `entry_point` header whose file matches no glob, `function-not-evidence` when it sits in a shell function's comment block (a shell function binds no `verifies`, AC-38), and `not-in-tag-channel` when it sits in a comment that is neither a function's block nor a header; no census count moves. A Go marker call outside a test has the reason `function-not-evidence` too (AC-108). | Test |
| FR-051-AC-45 | An unparseable `.sh` file (a tree carrying an error over its declaration structure) yields a per-file diagnostic naming the file and the line the error sits at, while the rest of the tree extracts normally. | Test |
| FR-051-AC-46 | A fixture audit script matching a declared `entry_paths` glob whose header comment carries a declared shell marker backs the `Static` matrix row it names in the coverage report, with the `verifies` relation on its `entry_point`; the same marker in a script matching no glob backs nothing and is reported by AC-44. | Test |
| FR-051-AC-47 | A Python test symbol's `qualified_name` is its bare function name for a module-level function and `Class.method` (nested classes dot-joined) for a method, the file stem never a prefix; a parametrized test is one symbol named by its source function; a TypeScript test symbol's `qualified_name` is the registered title exactly as written in source, an enclosing `describe` never qualifying it, and an `it.each`/`test.each` registration is one symbol named by its template title as written. For a fixture tree, `quire coverage --json` reports exactly these `(path, qualified_name)` pairs for its tagged tests: `(tests/test_x.py, test_top)` for a module-level pytest function, `(tests/test_x.py, TestC.test_m)` for a method of class `TestC`, `(tests/test_x.py, TestOuter.TestInner.test_n)` for a method of class `TestInner` nested in class `TestOuter` (both classes `Test`-prefixed, so the extractor and pytest both treat their methods as tests), `(tests/test_x.py, test_param)` for a `@pytest.mark.parametrize` function, `(tests/x.test.ts, adds)` for an `it('adds', …)` inside two nested `describe` blocks, and `(tests/x.test.ts, adds %s)` for an `it.each([…])('adds %s', …)` registration (PLAT-334, PLAT-335; the emitters' name equality with these pairs is `ix://agent-ix/quoin/FR-120` emitter rule E-2, and the emitter requirements are owned by `ix-trace-py` FR-001 and `ix-trace-ts` FR-001). | Test |
| FR-051-AC-48 | One emitter chain per language over the fixture tree of FR-051-AC-47 demonstrates `ix://agent-ix/quoin/FR-120` (E-10) with the `ix-trace-py` pytest plugin and the `ix-trace-ts` vitest reporter (`FR-001` in each of those repositories, which now own the emitter requirements): a run with `QUIRE_TRACE_EMIT=1` writes JUnit whose `<testcase>` for each tagged test carries `name` and `classname` equal to that test's `qualified_name`, a `file` attribute equal to its `path`, and the `trace` property with its ids; `quoin evidence record` over that file; and an obligation bound by the recorded ids. A **second run** of the same suite, required for each language, in which one tagged test fails (the pytest test fails when the environment variable `IX_TRACE_E2E_FAIL` is set, and the vitest test throws under the same variable) records that test as `fail` into a fresh evidence store and binds no obligation. The failing test calls `trace()` (vitest) or carries its marker (pytest) before it fails, so its recorded entry carries its ids and the unbound result is the failure's effect rather than the absence of ids. No other test of the fixture carries the failing test's ids (PLAT-334, PLAT-335). | Test |
| FR-051-AC-49 | An id-shaped token found by the advisory in a Rust, Python or TypeScript comment or docstring attached to a declaration yields one finding in `CoverageReport.diagnostics` under reason `trace-id-outside-marker` at FR-057 severity `warning`, naming the file, the 1-based line the token sits on, the qualified symbol, the id verbatim, and, for a symbol of an evidence kind, the exact text to write instead (AC-22 states what a non-binding kind receives). That text is rendered from the `template` of the first declared `markers` form for the file's language, with the id as a quoted literal (`#[trace("FR-007-AC-1")]`), or bare where the template writes a comment (AC-78: `/// Trace: FR-007-AC-1`), in which case the finding does not say that a comment never binds; where that form declares no template the finding names the form instead, and where the module declares no marker form for the language no finding is emitted because there is nothing to write. One finding per occurrence, an occurrence being one id on one line: a block naming three ids on three lines yields three findings, never a count and never a sampled subset, and the same id written twice on one line yields one. The finding is additive to the FR-050-AC-39 `unmatched_tags` record for the same token: it replaces neither that record nor the `mentions` entry, and neither suppresses it. The finding is emitted from the first release carrying it, behind no flag and with no quiet period. The advisory binds nothing and moves no total. An id that an `implements` form read is reported only under FR-050-AC-62, and a shell comment is reported only under AC-44. A token counts only when its **kind** — the leading alphabetic prefix, compared without case (`FR` for `FR-007-AC-1`) — is the kind of at least one id the loaded corpus's declared trace targets minted; when the corpus minted no id, no kind is declared and every id-shaped token counts (CR-215). The same kind test applies to `unmatched_tags` (FR-050-AC-39) and `mentions` (FR-077-AC-2); the census `tagged` count is unchanged. | Test |
| FR-051-AC-50 | The advisory fires whether or not the id is also backed: a token in a comment on a symbol that also carries a marker naming the same id, or a different id, still yields its finding, and a token inside a symbol's body or inside a string literal outside the annotation channel (AC-24) yields none. A tree whose every tag is a marker yields no `trace-id-outside-marker` finding, and fixing every reported occurrence silences the diagnostic. | Test |
| FR-051-AC-51 | A TypeScript `const`, `let` or `var` declarator, `export`ed or not and alone or inside a multi-declarator statement, whose initializer is a **wrapper chain** — a curried call `callee(...)(argument)` whose single argument is an arrow function, a function expression, or another wrapper chain — mints a Function symbol named by the declarator, with the identity and position of the arrow-valued declarator it parallels. An arrow-valued declarator keeps its own rule, a function-expression-valued declarator that is not wrapped still mints nothing, and a call that is not a curried call with one such argument (`memoize(fn)`, `callee(...)(memoize(fn))`) mints nothing. The rule reads only the shape of the call and names no function, so the engine carries no wrapper name; the module's `typescript_wrapper` form (FR-062) decides which chains bind a scope id. The symbol is a production Function, so the census `candidates` denominator is unchanged (PLAT-866). | Test |
| FR-051-AC-52 | The extractor reads `.native` and `.qsl` files through the QSL adapter and reports them as language `qsl`, and `SourceLanguage::Qsl` serializes as `qsl`. Every symbol it mints has kind `declaration` and id `qsl:<repo-relative path>::<label>`; a declaration head is a column-0 line at brace depth 0 matching `^([a-z][a-z0-9_]*)\s+([A-Za-z_][A-Za-z0-9_]*)` whose keyword is not `language`, `profile` or `model` (FR-094). A repository with neither a `.native` nor a `.qsl` file reports no `qsl` language, and either file extension under a model declaring no `formalizes` form mints symbols that carry no relation (CR-426). | Test |
| FR-051-AC-53 | The QSL adapter is line-level and needs no Cargo feature: a `.native` file whose braces do not balance yields a per-file diagnostic naming the file and the line, and the rest of the tree extracts normally (CON-2). | Test |
| FR-051-AC-54 | A symlink that survives rules 1-4 of the Source walk yields no symbol and one per-file diagnostic, reason `symlink-not-followed`, at severity `warning` (as AC-28 does), naming its repo-relative path, whatever its name and whether its target is a file, a directory, absent or outside the root. Exactly five precedence outcomes hold: a symlink inside a gitignored directory is removed by rule 3, counted in `ignored_source_files` exactly under the AC-55 predicate (a non-hidden entry whose name carries a supported source extension; any other symlink is uncounted), and not reported; a hidden-named symlink is removed by rule 2 and neither counted nor reported; a symlink matching a `source_exclude` glob is removed by rule 4, counted in `excluded_source_files` when its name carries a supported source extension, and not reported; a symlink inside a template tree is pruned by rule 1, counted in `excluded_source_files` when its name carries a supported source extension, and not reported; a symlinked document root (`spec -> real_spec`) is pruned by rule 1 and neither walked nor reported. A symlink itself contributes no symbols and no diagnostic about its target content; an in-root target that is itself a source entry surviving rules 1-4 is read independently through its own path and mints one set of symbols, so deleting that target removes its symbols and nothing else changes. A tree with no surviving symlink yields no such diagnostic, and the extraction, apart from the link's own diagnostic, is identical whether an absent or out-of-root target exists or not (CR-423, PLAT-1793). | Test |
| FR-051-AC-55 | A source file removed by rule 3 yields no symbols and no trace bindings, identically with and without a `.git` directory; un-ignoring the file yields its symbols. The extraction counts the supported-extension, non-hidden entries removed by rule 3 (those under an ignored directory included) and FR-050-AC-69 states how the report carries that count; a `.gitignore` line that removes a test directory is therefore visible in the report. A file matched only by a user-global ignore file, by `.git/info/exclude` or by an ignore file above the code root is extracted. With code root `packages/x`, a repo-root `.gitignore` entry `packages/x/node_modules/` does not apply, so those files are extracted: a committed ignore file above a deliberately scoped subdirectory is not consulted. A tree unpacked beneath an unrelated directory that is itself a git repository whose `.gitignore` is `*` (a home-directory dotfiles repository) extracts byte-identically to the same tree elsewhere. Hidden controls: a hidden-named directory holding a `.rs` file and a hidden-named source file (`.gen.rs`) each yield no symbols, and their non-hidden twins yield theirs. Extraction of one fixture tree is byte-identical under any `HOME` and `XDG_CONFIG_HOME` (CR-423, PLAT-1793). | Test |
| FR-051-AC-56 | When AC-31 reports colliding symbol ids, the symbol-table report (AC-23) attributes each declaration's own ids: a symbol record's `trace_ids` and `implements` hold exactly the relations bound on that declaration, so a second `#[cfg]` variant carrying a marker lists its ids on its own record rather than an empty list and the first variant never lists both. The set of relations in the graph is identical under any order the colliding declarations are discovered in; a coverage criterion backed only by the second variant is backed; and an inverse query by the shared `path#qualified_name` ref (FR-077-AC-4) returns the claims of all colliding declarations. A control file with no collision attributes exactly as before (CR-423, PLAT-1793). | Test |
| FR-051-AC-57 | Symbol **identity** (id, kind, qualified name, language, path), the relations and mentions each symbol carries and the counts are unchanged by an edit that touches no part of that symbol, and by presenting the same tree in a different file-discovery order: for every file not edited the extraction is byte-identical, and in the edited file every symbol the edit does not touch keeps its identity and relations. Position attributes (`line`, `end_line`, leading line, `column`) are non-identity (Symbols section) and are asserted separately: they are unchanged in files not edited and for symbols above an edit, and a symbol below an insertion in the same file keeps its identity while its lines shift by the inserted line count. A marker naming an id that no declared target mints still binds its `verifies` relation, because the id is matched exactly with no hierarchy expansion (FR-077-AC-6) and is returned by a forward query (FR-077-AC-1); it is reported in `untracked_symbols` (FR-050-AC-5). FR-050-AC-39 does not apply to it: that record is for generic id-shaped tokens no declared form bound. Correcting or removing the stale marker changes only that symbol's relations and its `untracked_symbols` entry (CR-423, PLAT-1793). Exception: an edit that changes the language a `.h` is read in (AC-71) changes the language, and with it the id, of every symbol of that file. A header with a Unity test changes its language only where C can no longer read it; the test is then a function. | Test |
| FR-051-AC-58 | An eligible regular `.lean` path appears in the scoped Lean source inventory without contributing a source-derived declaration. Excluded files, ignored files and symlinks remain outside that inventory. | Test |
| FR-051-AC-59 | A mixed tree with a Lean source file and an ordinary QSL declaration still exposes the ordinary declaration without any Lean export. A file containing only a Lean comment marker contributes no claim. A tree without Lean source retains its extraction results. | Test |
| FR-051-AC-60 | The C adapter reads `.c` and `.h` (a `.h` can be read as C++ instead, AC-71); the C++ adapter reads `.cc`, `.cpp`, `.cxx`, `.hh`, `.hpp` and `.hxx`. Each adapter extracts function definitions and named containers from its matching grammar. A container is the definition of a class, struct, union, enum or namespace, which is the declaration that has the body: a mention (`struct lamp *p`, `sizeof(struct lamp)`) and a forward declaration (`struct lamp;`) yield no container, and neither does the type of a C++ `new` expression or trailing return type whose braces hold an initialiser or a function body (`new struct lamp{1}`, `[]() -> struct lamp { }`), so the symbol id names the definition. A class, struct, union or enum without a name that a `typedef` defines takes the first plain name the `typedef` declares (`typedef struct { … } lamp_t;` is `lamp_t`), and its C++ members carry that name. One that has its own name keeps it, and a `typedef` that declares only pointers or arrays of the unnamed type (`typedef struct { … } *lamp_ref;`) yields no container for it. Other language files do not enter these adapters. | Test |
| FR-051-AC-61 | A C or C++ `syntax: comment` marker reads only grammar comment nodes in the contiguous standalone comment block immediately preceding a symbol. A trace-id-shaped token in a string, character literal, macro replacement text, executable code, a body comment or a detached/trailing comment cannot bind; the same marker text in the leading comment block can bind. `trace_tags.implements` for C and C++ also requires a `syntax`, `comment` or `c_macro` (AC-91); it never scans raw declaration or body text. The symbol of a definition that a template, `typedef`, `extern "C"`, `friend` or variable declaration encloses reads the comment block directly above that enclosing declaration, unless a block stands directly above the definition itself. A comment directly above an `extern "C" { … }` block, a declaration without a body or a `struct`, `union` or `enum` that gets no name (AC-60) binds nothing, and neither does one that a blank line separates from the definition. | Test |
| FR-051-AC-62 | A C function is a test symbol exactly when its definition has a same-file Unity `RUN_TEST` registration with one or two arguments, inside a manual same-file `main` runner between direct zero-argument `UNITY_BEGIN()` and `UNITY_END()` calls, and the source directly includes `unity.h`. Each `RUN_TEST` has an identifier first argument and, when present, an integer second argument. Registration resolves to exactly one definition in that translation unit; one that does not is reported under AC-72 and makes nothing a test. An unregistered function whose name begins with `test` is production code; runner calls outside that window, duplicate definitions, and declarations in another file do not qualify it. In C++, GoogleTest `TEST`, `TEST_F`, `TEST_P`, `TYPED_TEST` and `TYPED_TEST_P` definitions require a direct `gtest/gtest.h` include; CppUTest `TEST` and `IGNORE_TEST` definitions, and `TEST_GROUP`/`TEST_GROUP_BASE` containers, require a direct `CppUTest/TestHarness.h` include. A recognized framework macro is accepted only as a clean top-level function definition with a function declarator, compound body, exact identifier arguments and no explicit return type; group macros have their framework-specific argument count. Direct grammar includes are required, and a whole-file definition or undefinition of a framework macro disables its classification. A same-named macro without its framework include, a local macro redefinition, an ordinary call, and a prototype without a body mint no test. GoogleTest `DISABLED_` suite or case names and CppUTest `IGNORE_TEST` carry `ignored: true`; CppUTest `DISABLED_` names do not. Test and group macro shapes are distinct, and ignored tests do not back coverage. Registrations are source-local. | Test |
| FR-051-AC-63 | C and C++ adapters are independently opt-in through `c-symbols` and `cpp-symbols`. A build with neither feature excludes both grammars, and enabling one does not enable the other. `make ci` runs the test suite with both features enabled. | Test |
| FR-051-AC-64 | For C and C++, a malformed declaration header, including a malformed framework test macro argument list, yields the per-file diagnostic of AC-9. A body-local ERROR or MISSING node in a test macro definition retains that test symbol but suppresses only its `verifies` claim; healthy siblings and their claims remain, and so does the `implements` claim of a C or C++ function whose body holds such a node. An unfinished header, absent body or prototype does not mint a test. A pure virtual member (`virtual ~Lamp() = 0;`) is a declaration: it yields no symbol, and a comment above it claims nothing. | Test |
| FR-051-AC-65 | The stable `c` and `cpp` language labels are accepted by the published assurance and coverage schemas. | Test |
| FR-051-AC-66 | A C or C++ symbol carries the name its own declarator declares: a function whose return type is a pointer, reference, rvalue reference, array reference or function pointer, whose parameters are named, or which carries `const`, `noexcept`, an attribute, a trailing return type or K&R parameter declarations, is listed under its own name and never under the name of a parameter, attribute, template argument, return type or initialiser. Name parts are joined with `.` whether written as nested scopes or as a qualified name (`namespace a::b` gives `a.b`). A template specialisation carries the template's name without its arguments. A destructor is `~Name`, distinct from the constructor `Name`; an operator is `operator` with its symbol (`operator==`, `operator new[]`); a conversion operator is `operator` with its target type (`operator const char*`); the spacing written in the source does not change these names. A class, struct or namespace without a name yields no container, and what it holds is named as if it stood outside it. | Test |
| FR-051-AC-67 | A C or C++ definition whose own name cannot be read yields no symbol and one diagnostic, reason `unnamed-declaration`, at severity `warning`, naming the file and the line; every other symbol of the file is extracted. No other text of the declaration, and no name the grammar offers in its place, stands in for the name. The outcome is the same for each of these forms: a declarator that names nothing; a body the grammar attaches to no definition, as it does for a K&R definition with a pointer return type (`char *name(id) int id; { }`); a name that a macro makes (`int PRIV(name)(int x) { }`, `FN(name)(int x) { }`), a function name in parentheses directly after a bare type name (`T (name)(int x) { }`) included, because it reads the same; a macro call that holds the place of a definition (`DEFINE(name) { }`); a pointer, reference or array with a body, which no definition has (`DEFINE(*name)(int x) { }`); in C a macro without a semicolon before a call with a block that holds two or more bare names (`GUARD` before `foreach(x, xs) { }`) or before a control statement (`GUARD` before `if (x) { }`); in C++ a function without a return type that is no constructor, destructor or conversion operator; and a class, struct, union, enum or namespace head that the grammar reads as a function (`class Lamp { };` in a file read as C, or a head behind a macro that AC-73 cannot tell from the name, `struct EXPORT LAMP { int a; };`), whose members yield no symbol either. The head of an enum that the grammar reads as a variable is reported in the same way where no variable can be meant and AC-73 does not read it: `enum class EXPORT COLOUR { red, green };`, and without `class` when the list holds more than one entry. Limit: an exported class whose body is empty or holds only macro names (`struct EXPORT Lamp { Q_OBJECT };`), or an exported plain enum with one entry, reads the same as a variable with an initialiser list, and yields neither a symbol nor a diagnostic. Limit: `DEFINE(*name())(int x) { }` reads the same as a function that returns a function pointer, and a guard macro before a call with one bare name, or in C++ with any number, reads the same as a function whose parameters have no names; these are listed. Limit: in a `.c` or `.h` file a definition that returns a bare type name by value and has two or more parameters, all of them one bare name, reads the same as a guard macro before a call, and is reported and not listed, although C23 and C++ allow it (`row_t get(row_t, col_t) { return 0; }`); it is listed when one parameter has a name, or when it returns a built-in type, `size_t` or a pointer. In the body of a function or lambda the languages define no function, so nothing there that the grammar reads as a function definition yields a symbol, a test, a claim or a definition that a Unity registration can resolve to. The methods of a local class are defined in that class and yield their symbols, and so do the members of a CppUTest group, under the group's name. A macro call with a block (`TRACE(TLS) { }`) in a body is a statement and gives no diagnostic. Text in a body that has the shape of a function definition (a type and a declarator with a parameter list, or a qualified, destructor or conversion operator name with one) gives one diagnostic, reason `definition-in-body`, at severity `warning`, naming the file and the line: a GNU nested function, a definition that a misread brace moved into the body, or two macros in a row (`GUARD` before `foreach(x, xs) { }`). | Test |
| FR-051-AC-68 | A `.h`, `.c` or C++ file whose declarations stand between the two halves of the linkage guard (`extern "C" {` alone inside one `__cplusplus` conditional, its `}` alone inside a later one) yields the same symbols, at the same lines and columns, as the file has with both halves replaced by blank lines. The conditional is written `#ifdef __cplusplus`, `#if defined(__cplusplus)` or `#if defined __cplusplus`; spacing, blank lines and comments that end on their own line may vary, and `{` may stand on its own line. A guard with any other content, with an `#else` branch, without its counterpart, or whose two halves stand in different brace scopes is not read this way, and the file is reported under AC-9. A guarded file that is unreadable for another reason is reported at that reason's line. | Test |
| FR-051-AC-69 | A body under a GoogleTest or CppUTest macro name that AC-62 does not accept as a test or test group (`TEST(Suite, Case) { }` in a C++ file without the direct framework include, with a macro the file redefines, or in a shape or place AC-62 excludes, such as a return type (`void TEST(S, C) { }`, `int *TEST(S, C) { }`) or a macro without a semicolon before it, or a conditional around it) yields no symbol and one diagnostic, reason `uncounted-test`, at severity `warning`, naming the file, the line, the macro and the cause. The same body with the direct include, at file or namespace level, yields the test and no such diagnostic. | Test |
| FR-051-AC-70 | In a C or C++ file, the branch that a literal condition disables, the first branch of `#if 0` or every other branch of `#if 1`, yields no symbol, test, claim or diagnostic of its own, no definition that a Unity registration can resolve to, and no include or macro definition that decides whether a test counts. The remaining branches are read as without this rule. No other condition is evaluated: `#if (0)`, `#if FEATURE` and `#ifdef` leave both branches in place. A disabled branch whose text the grammar cannot read still leaves the file reported under AC-9; a `.h` with C++ text there that C cannot read is read as C++ where AC-71 allows it. | Test |
| FR-051-AC-71 | A `.h` is read with the C grammar first. Without a fault that reading stands, and the C++ grammar does not read the file. A fault is an unparseable reading (AC-9), an ERROR or MISSING node, or a body after a declarator without a parameter list, which is how C reads `class Lamp { };` and `namespace room { }`; a macro call with a block in a function body (AC-67), a definition that AC-67 reports although C allows it, and text in a disabled branch (AC-70) are none. With a fault, and in a build with both `c-symbols` and `cpp-symbols`, the C++ grammar reads the file too. If C cannot read the file and C++ can, the C++ reading stands. If both read it and the C reading holds a Unity test, the C reading stands. If it holds none, the C++ reading stands only when it yields a symbol, compared by name and line, that the C reading does not. In every other case the C reading stands with its diagnostics, also where the C++ reading is unparseable; a file that neither grammar reads is reported under AC-9 at the line of the C reading. No word of the text decides. The reading that stands is the language of the file for everything: under the C++ reading its symbols, ids, tests, claims, trace-tag forms and diagnostics are those the same text gives in a `.hpp`, with the language `cpp`. So a header without a fault gives its C output also where C++ refuses it (a variable named `class`, an implicit conversion of `void *`, a K&R definition). Without `cpp-symbols` a `.h` is read as C alone; without `c-symbols` it is source of the unavailable language C (AC-29). Limit: a Unity `main` in a `.h` that C cannot read and C++ can registers nothing, because AC-62 reads Unity in C only. | Test |
| FR-051-AC-72 | A Unity registration in the form and place of AC-62 whose function the file does not define, or defines more than once, yields one diagnostic, reason `unbound-registration`, at severity `warning`, naming the file, the line of the registration and the function. It makes nothing a test. Every other symbol, test and claim of the file is the same as without that registration. | Test |
| FR-051-AC-73 | A macro name that stands where C and C++ allow no further name does not keep the definitions around it from being read. The file is read with the name, and its arguments if it has any, replaced by spaces of the same length; no macro is expanded, no list of macro names is used, and nothing else moves. The places are these. (1) The head of a class, struct, union or enum definition: `class LAMP_API Lamp : public Device { … };`, `class API(1) Lamp { … };`, `struct __packed lamp { … };`, `struct lamp __packed { … };`, `class LAMP_API Lamp FINAL { … };`. A name with arguments before the class's name is a macro; after it, only one that is spelled as a macro and whose body has no `return` of its own, because `struct lamp make(int a) { … }` is a function. Of several names without arguments the class's own is the one before `::` or `<`; else the only one with a constructor or destructor in the body; else the only one not spelled as a macro, which is a name without a lower-case letter or one that starts with `__`. Where that names none, nothing is replaced. The definition needs a base clause, or a body with a member of its own (a `;`, or a parameter list and a body); an enum needs `class`, `struct`, an underlying type or more than one entry. So `struct point origin{1, 2};` and `class LAMP_API Lamp;` define nothing. (2) A member position in a class body: a name with or without arguments that no declaration can start, because the end of the class, an access label, a further such name, a directive, or `friend`, `using`, `template`, `typedef` or `static_assert` follows (`Q_OBJECT`, `Q_PROPERTY(int level READ level)`); the name after the access word in `public slots:`; and a label before a declaration (`signals:`), which `uint32_t : WIDTH;` is not. (3) The specifiers of a function, variable or member declaration outside function bodies, parameter lists and initialisers: `LAMP_API void f();`, `static LAMP_INLINE lamp_t g()`, `void LAMP_API h()`, `API(1) int k()`, `LAMP_API Lamp();`. A declaration has one type, and a constructor, destructor or conversion operator none, so each further name before the declared one is a macro. A name with arguments counts only before the type, and at file level only before a function whose name is not among those arguments, because `f(a) int a; { }` defines `f`. The name of a function definition is never replaced: where the word in its place can be a macro around the parameters (`int level P((int a)) { }`, or `int level ARGS(a) { }` with a macro's spelling), nothing is. A variable or a prototype yields no symbol, so which of its names is replaced changes nothing. A macro whose arguments hold a preprocessor directive stays. A definition behind a macro has the line and column of its first remaining word; a comment above a macro on a line of its own binds nothing to the definition below it. Limits: a macro that itself opens a namespace or makes a name is not followed, so what it changes is not seen, as anywhere else; a macro in a parameter list, after a declarator or in a namespace head, and a macro call without a semicolon that no declaration follows, stay unread. | Test |
| FR-051-AC-74 | The reading of AC-73 is tried only for a file whose reading without it is unparseable (AC-9) or gives an `unnamed-declaration` warning (AC-67); the output of every other file is the same as without AC-73. It takes the place of that reading only when it is parseable and holds every symbol of that reading, with the same kind, name, ignored flag and comment block, so no symbol, test or claim is lost by it. A file that it cannot read either is reported under AC-9 at the first cause that remains. For a `.h` in a build with both adapters, AC-71 first decides between the readings without AC-73. If neither can read the file, or C stands with such a warning and without any symbol, AC-71 decides again between the two readings of AC-73, C first, so a header in which C then finds a Unity test stays C. In every other case only the language that stands is read again, so the language and the ids of the file do not change. | Test |
| FR-051-AC-75 | A file is read, and yields the symbols, tests and claims it yields with shallow nesting, however deep its constructs nest: every adapter reads nesting far deeper than the call stack allows, on a 2 MiB thread stack too, in time proportional to the length of the file where the nesting yields no name. Nested declarations that are read, up to the limit below, take time and yield output that grow with the square of their depth. C++ template argument lists (`A<A<int>>`) are read to 20,000 levels in the name of an operator and to 768 levels in the type of a variable in a function body. At file level, a list closed by `>>` in a variable, parameter or return type is read to 8 levels and refused from 16, which is reported as an unparseable file (AC-9). Beyond 20,000 levels is a known limit: no bound on time is promised, so a run over such a file may not end, and nothing is reported for it. Two things are reported as an unparseable file (AC-9) instead: more than 4096 declarations nested in one another that each yield a symbol or name what they enclose, or as many curried calls in one another in TypeScript; and nesting that the grammar itself refuses. Neither ends the process, and the other files of the tree yield what they yield without that file. | Test |
| FR-051-AC-76 | In Rust, Python and TypeScript a `trace_tags.markers` form binds a `verifies` id only from the syntax node that the language makes a marker of that test: an outer attribute of the declaration in Rust, a decorator of the `def` in Python, a call in the body or the arguments of the registration in TypeScript; and the two further places of AC-77, the call that wraps a TypeScript registration (`trace(..)(it(..))`) and the attributes of the functions that a Rust `fuzz_target!` calls. A TypeScript call is a marker only when every argument is a string, a name (dotted or not), a number, a template literal without a substitution, or a list of those; a call with any other argument (a boolean, an object, a cast, a computed value, a list in a list, a template literal with a substitution) is no marker and binds nothing. A template literal without a substitution is read as the string it spells, alone or in a list: the backticks are no part of the id, and a name beside it in the list takes no id from the call. The same marker text in a line, block or doc comment, a docstring, a string, a raw string or a template literal, the argument of another attribute or decorator, the body of a macro that declares no test, or on a declaration nested inside the test or standing beside it on the same line mints no `verifies` relation for that test and backs no row. A TypeScript member call (`debug.trace("FR-001-AC-1")`) is no marker, except on a name that the file binds to a whole module (`import * as ns`, `import ns = require(...)`, or a top-level `const`, `let` or `var` declaration `ns = require("...")`). A comment inside the argument list of a marker is no argument. | Test |
| FR-051-AC-77 | Every marker that stands at the place of AC-76 binds each id it names, however it is written: wrapped over several lines, with a trailing comma or a comment between the arguments, above, below or between other attributes (`#[cfg_attr(...)]`, `#[ignore]`) or decorators (`@pytest.mark.parametrize`), separated from the declaration by a comment or a blank line, repeated, on a benchmark, on a test inside `proptest! { }`, and in TypeScript on a registration made through a modifier chain or `each`, anywhere in its body outside a declaration nested in it (a function, class or method, the constructor of an unnamed class included, or a name, an assignment target or an object property bound to one, whether or not it is a symbol of its own), or as the call that wraps the registration (`trace("FR-001-AC-1")(it(...))`). Whether the call is reached at run time is not judged: one after a `return` binds. A Rust `fuzz_target!` takes the outer attributes that stand at file level before it and belong to no other symbol, and those of each file-level function, not itself a test, that its body calls by name alone (`fuzz_target!(\|data\| helper(data))`). | Test |
| FR-051-AC-78 | A `trace_tags.markers` form for Rust, Python or TypeScript can declare a comment as its marker by a pattern that matches from the comment's own opener (`//\s*Trace:\s*(.+)`, `#\s*trace:\s*(.+)`, or the leading `*` of a block comment line; the further slashes of a `///` doc comment belong to the opener; a comment that trails a decorator or attribute of the declaration belongs to it; a comment on a line of its own between a Python class or block header and its first statement belongs to the declaration that statement begins, and a comment on the line of a Python class header belongs to the class), or by a `template` that writes the opener (`/// Trace: {ids}`), and its pattern then matches right after the opener too (`Trace:\s*(.+)`). Such a form binds only from comment nodes of the annotation block of the test (for a `fuzz_target!`, the comments at file level before it that belong to no other symbol, and those of the functions whose attributes it takes under AC-77), never from a string, from code or from a comment in the body. A form that writes the opener in neither declares code: it never binds from a comment, and a commented-out line is no opener, so `// #[trace("FR-001-AC-1")]` stays unbound under a form for `#[trace(...)]`. | Test |
| FR-051-AC-79 | The advisory of AC-49 and the binding give one answer for each id in a comment: an id that a comment form bound (AC-78) yields no `trace-id-outside-marker` finding for that occurrence, and an id in the annotation block that did not bind, a commented-out marker included, yields one. | Test |
| FR-051-AC-80 | A directory that survives rules 1-4 of the Source walk and cannot be listed yields one diagnostic, reason `unreadable-directory`, at severity `error`, naming its repo-relative path. The rest of the tree extracts normally. A root or directory that is not there yields none. An ignored directory yields none, and neither does one that `source_exclude` matches by its name or by everything below it (`tests/fixtures/**`). | Test |
| FR-051-AC-81 | The extraction and the symbol graph list as unread each source file that cannot be opened or is not UTF-8 (`unreadable`), each that its adapter cannot parse (`unparseable`, AC-9), each generated JavaScript file of AC-95 (`source-kind-not-read`), and each directory of AC-80 (`unreadable-directory`), with the path and the message of its diagnostic. No other diagnostic gives an entry: a file of which a part was not read, a symlink (AC-54) and a language without an adapter (AC-29) are not unread files. A consumer that refuses unread inputs therefore refuses a tree with a generated file, unless `source_exclude` or an ignore file (AC-55) removes it. | Test |
| FR-051-AC-82 | A Rust outer attribute written with a path (`#[ix_trace_rs::trace("FR-001-AC-1")]`, with or without a leading `::`) is read by a `trace_tags.markers` form for its last segment (`#[trace(...)]`) as the short spelling is, and binds the same ids. A form that spells the path itself still matches the attribute as written. | Test |
| FR-051-AC-83 | A `#define` or `#undef` of `RUN_TEST`, `UNITY_BEGIN` or `UNITY_END` anywhere in a C file outside a branch that AC-70 disables, one inside any other condition included, means the file holds no Unity test. Each registration of the manual runner then yields one diagnostic, reason `unbound-registration`, at severity `warning`, naming the file, the line of the registration, the macro and the line that defines or undefines it. A file that defines none of the three is read as without this rule. | Test |
| FR-051-AC-84 | With the `ada-symbols` feature, an Ada or SPARK file (`.ads`, `.adb`) yields a `container` for each package, protected unit and task, and a `function` for each subprogram and entry (specification, body, stub, renaming, instantiation), named by the dotted path of the units around it; a subunit is named under its parent. A procedure body named `Test` or `Run_Test` (AUnit `Simple_Test_Cases`) or starting `Test_`, in any case, or registered in the same file by `Register_Routine` or a test caller's `Create`, is a `test_function`. A registration names the routine by `'Access`, `'Unchecked_Access` or `'Unrestricted_Access`. A test caller is an instance of `AUnit.Test_Caller` that the file declares, whatever its name, called as `Name.Create` or, where a `use` clause names it, as `Create`; an instance declared in another file is read only where its name ends `Caller` and the call writes it; a specification alone never is. A build without the feature records Ada as unavailable (AC-29) | Test |
| FR-051-AC-85 | An Ada trace tag binds only from the comment block directly above its declaration (own-line `--` comments, ended by a blank line or by code), at the comment's own opener; `verifies` forms bind on a test and `implements` forms on a package or subprogram. A tag in a string, in a trailing comment, in the middle of a comment sentence, after the declaration or above a blank line binds nothing | Test |
| FR-051-AC-86 | An Ada file that is not read whole yields no symbol and no binding and is listed as unread (AC-81): one with any syntax error, preprocessor line, merge conflict marker, string that runs over a line or statement outside every library unit, or one that is not UTF-8 | Test |
| FR-051-AC-91 | A `trace_tags.markers` or `trace_tags.implements` form for C or C++ can declare `syntax: c_macro`. It reads **marks**: a macro invocation `NAME("id", …);` that stands where a declaration can start, which includes the line after a name or a call that has no semicolon. `NAME` has no lower-case letter; the arguments are 1 to 16 plain string literals, each on one line, not empty, without a prefix, an escape or a second literal beside it; the semicolon belongs to the mark. The engine knows no macro name: the declared `pattern` decides which marks are a form's, and it must match the whole mark from the name through the semicolon. Spacing and line breaks inside the mark stay in the matched text and a comment inside it reads as spaces, so an id in that comment binds nothing. The same text in a comment (a line comment that ends in a backslash continues on the next line), a string or a macro definition, a mark without its semicolon or with any other argument, and one inside parentheses bind nothing under such a form, and a comment form reads no mark. A `markers` form binds a mark to a test and an `implements` form binds it to a production symbol; a pattern that matches only a part of a mark binds nothing, and under `implements` it yields the `partial-implements-syntax-match` warning of FR-062-AC-25. Module load rejects `c_macro` on a form of another language, naming the form. | Test |
| FR-051-AC-92 | A mark binds to the one definition that starts at the next code after it: a function, a method inside or outside its class body, a class, struct, union, enum or namespace, a type that a `typedef` names (AC-60), or a Unity, GoogleTest or CppUTest test or group. Stacked marks all bind to that definition; blank lines and comments between a mark and the definition change nothing. The definition starts where its `template`, `typedef`, `extern "C"`, `friend` or variable declaration starts. A mark directly above a declaration without a body, an access specifier, a preprocessor directive, an `extern "C" { … }` block or a type that gets no name binds nothing, and never the definition after that. A mark binds neither the members nor the container of its definition. The marks above a test whose body has an ERROR or MISSING node bind nothing, as its comments do (AC-64). | Test |
| FR-051-AC-93 | Marks do not change how the rest of a C or C++ file is read. The file is parsed with each mark replaced by spaces of the same length, except that its semicolon stays where the text before the mark ends in a name, a call or the body of a type, so a mark in a C++ class body leaves the class, its members and their names, lines and columns as they are in the file with blank lines in place of the marks, a mark is no fault under AC-71, and the change impact analysis (FR-099) reads the file as extraction does. A comment block reads through each mark of its definition that a declared `c_macro` form reads: a comment form binds a comment that stands directly above, below or between them. A macro call that no such form reads ends the block, as other code does. A file without a mark yields what it yields without this rule. | Test |
| FR-051-AC-94 | The TypeScript adapter reads `.js`, `.mjs`, `.cjs` and `.jsx` with the grammar that accepts JSX, and `.mts` and `.cts` with the TypeScript grammar. Their symbols, tests, claims and mentions are those the same text gives in a `.tsx` or `.ts` file, with the language `typescript`, so the declared `typescript` tag forms bind in them, and coverage, the matrix and a trace query report those bindings. The module symbol is named by the path without its extension. Limit: a function that is only assigned to a member (`exports.run = function () { }`) yields no symbol, as in TypeScript. Limit: a `node_modules` directory is read as any other directory, unless an ignore file (AC-55) or `source_exclude` removes it. | Test |
| FR-051-AC-95 | Generated JavaScript is not read. A file named `*.min.js`, `*.min.jsx`, `*.min.mjs` or `*.min.cjs`, and a `.js`, `.jsx`, `.mjs` or `.cjs` file with a line longer than 50,000 bytes, yields no symbol and one diagnostic, reason `source-kind-not-read`, at severity `warning`, naming the file and which of the two it is. The file is listed as unread (AC-81). The change impact analysis counts it against completeness only as FR-099-AC-23 states. | Test |
| FR-051-AC-96 | With the `csharp-symbols` feature, a C# file (`.cs`) yields a `container` for each namespace, block or file-scoped, and each class, struct, record, interface, union and enum, and a `function` for each delegate, method, constructor, finalizer, operator, conversion, property, indexer, event with accessors and local function, named by the dotted path of the declarations around it (`Plant.Pump.Start`). A member of an `extension` block is named under the class around the block. Overloads share an id (AC-31). A method is a `test_function` exactly when an attribute without a target on it is written `Fact`, `Theory`, `Test`, `TestCase`, `TestCaseSource`, `TestMethod` or `DataTestMethod`, bare or qualified, with or without the `Attribute` suffix and with or without type arguments (`[TestCase<int>(1)]`); no other name and no other declaration is a test. A test is ignored (AC-27) when its `Fact` or `Theory` names a `Skip` reason, without `SkipWhen` or `SkipUnless`, or when it or a type around it has an `Ignore` attribute. A build without the feature records C# as unavailable (AC-29) | Test |
| FR-051-AC-97 | A `trace_tags.markers` or `trace_tags.implements` form for C# declares `syntax: csharp_attribute`; module load rejects a C# form without it and the syntax on a form of another language, naming the form. The candidate is one attribute as written, name and argument list without the brackets, alone or in a shared list (`[Fact, Trace("FR-007-AC-1")]`), and the `pattern` must match all of it. It belongs to the one declaration of AC-96 that carries the list, and the attributes of all its lists count. A `markers` form binds it to a test and an `implements` form to any other declaration, never the reverse. A pattern that matches a part of an attribute binds nothing, and under `implements` it yields the `partial-implements-syntax-match` warning of FR-062-AC-25. An attribute with a target (`[method: …]`, `[return: …]`), and one on an accessor, a parameter, a lambda, a field or an enum member, binds nothing, and neither does the same text in a comment, an XML documentation comment or a string of any form | Test |
| FR-051-AC-98 | The branches of a C# `#if` are read as follows. A branch that no build compiles is not read: its condition, or that of an earlier branch, is decided by `true`, `false` and the names that the file itself sets with `#define` and `#undef`, joined by `!`, `&&` and `\|\|`. It may hold any text. Every other branch is read, also beside its `#else`. Where the branches do not form one readable text together, or an attribute in one branch would fall to a declaration in another, only the first readable branch of each `#if` is read, and each branch left out yields one `unread-branch` warning naming the file and line. A `#if` in a comment or a string is no directive, and the holes of an interpolated string are read as code | Test |
| FR-051-AC-99 | A C# file that is not read whole yields no symbol and no binding and is listed as unread (AC-81): one with a syntax error anywhere, or a `#if`, `#elif`, `#else` or `#endif` without its counterpart | Test |
| FR-051-AC-100 | With the `java-symbols` feature, a Java file (`.java`) yields a `container` for each class, record, interface, enum and annotation interface, and a `function` for each method, constructor and compact constructor, named by the package and the dotted path of the declarations around it (`plant.Pump.start`). The package itself is no symbol. A member of an enum constant or of an anonymous class is named under the declaration around it. Overloads share an id (AC-31). A method is a `test_function` exactly when it is a member of a named type that is not itself declared inside a method or an anonymous class, and an annotation on it is written `Test`, `ParameterizedTest`, `RepeatedTest`, `TestFactory` or `TestTemplate`, bare or qualified, or its class directly around has a `Test` annotation and the method is `public`, not `static`, returns `void` and has no TestNG configuration, `DataProvider` or `Factory` annotation. No import and no annotation of an annotation is resolved. A test is ignored (AC-27) when it or a type around it has a `Disabled` or `Ignore` annotation, or when the `Test` annotation that makes it a test says `enabled = false`. A build without the feature records Java as unavailable (AC-29) | Test |
| FR-051-AC-101 | A `trace_tags.markers` or `trace_tags.implements` form for Java declares `syntax: java_annotation`; module load rejects a Java form without it, one with `comment`, and the syntax on a form of another language, naming the form. The candidate is one annotation as written, from its `@` to the end of its arguments, and the `pattern` must match all of it. It belongs to the one declaration of AC-100 whose modifiers hold it. A `markers` form binds it to a test and an `implements` form to any other declaration, never the reverse. A pattern that matches a part of an annotation binds nothing, and under `implements` it yields the `partial-implements-syntax-match` warning of FR-062-AC-25. An annotation inside another annotation, and one on a package, field, enum constant, record component, parameter, local variable, lambda parameter or type use, binds nothing, and neither does the same text in a comment, a string or a text block | Test |
| FR-051-AC-102 | A Java file with a syntax error anywhere, a method body included, yields no symbol and no binding and is listed as unread (AC-81), because a missing `}` can hide the methods after it. A module import (`import module java.base;`) that starts its line is no error: the file is read as if the line were blank. Code that the grammar does not know, such as a statement before `super(...)`, is an error | Test |
| FR-051-AC-103 | An optional property named `abstract` (`abstract?: T`) in a TypeScript type literal or in the body of an interface, inside a function or not, does not make the file unread, although the grammar reports an error there. A file with any other error in its declaration structure stays unread | Test |
| FR-051-AC-104 | In a `.c` or `.h` file read as C that includes `unity_fixture.h` itself, the macros of the Unity fixture extension are read without expanding them. `TEST(group, name)` and `IGNORE_TEST(group, name)` at file level yield a `test_function` named `group.name`, the second marked ignored, with the comments and marks above it. `TEST_SETUP(group)`, `TEST_TEAR_DOWN(group)` and `TEST_GROUP_RUNNER(group)` yield a function named `group.` and the macro name. `TEST_GROUP(group);` yields nothing. Lines and columns are those of the source. A syntax error in a test body suppresses its `verifies` claim (AC-64). A macro that the file defines or undefines, or that stands in a conditional, yields no symbol and one diagnostic, reason `uncounted-test`. A use in any other shape, and every file without the include, is read as without this rule. | Test |
| FR-051-AC-105 | With the `go-symbols` feature, a Go file (`.go`) yields a `container` for each type that a package-level `type` declaration names: a struct, an interface, a defined type, an alias or a generic type, alone or in a group. It yields a `function` for each function (`Start`) and for each method, named by its receiver type and its own name (`Pump.Start`), whether the receiver is a pointer, a value or generic (`func (s *Stack[T]) Push()` is `Stack.Push`, `func (Map[K, _]) Get()` is `Map.Get`). The container of a method is its type when the same file declares that type, else none. The package name and the import path are never part of a name. A function, method or type named `_`, a local type, a function literal, a `var`, a `const` and a method of an interface yield no symbol. Several `init` functions of one file share the id of `init` and yield no `symbol-id-collision` warning (AC-31), because Go allows them and nothing can name one; each keeps its own ids (AC-56). A build without the feature records Go as unavailable (AC-29) | Test |
| FR-051-AC-106 | A Go function is a `test_function`, a `benchmark` or a `fuzz_target` exactly when the `go` command runs it as one: its file name ends in `_test.go`, its name is `Test`, `Benchmark` or `Fuzz`, alone or followed by a character that is not a lower-case letter (`Test_x`, `Test1`, `TestÉ`), it has no receiver, no type parameters and no result, and its one parameter has the type `*T`, `*B` or `*F` to match, bare or qualified by one name (`*testing.T`). `Testxxx`, `TestMain(m *testing.M)`, a helper, an `Example` function, a method of a test suite type and the same function in any other file are functions. No import is resolved | Test |
| FR-051-AC-107 | A `trace_tags.markers` form for Go declares `syntax: go_call` and a `template` that is a call; module load rejects a Go form without either, a Go form with another syntax, and `go_call` on a form of another language or under `trace_tags.implements`, naming the form. The candidate is a call that is an expression statement of its own, at any depth in the body of a function, through a name, plain or dotted (`ixtrace.Verifies`), whose first argument is an identifier and whose other arguments are plain string literals: `"..."` without an escape, or a raw string without a quote, a backslash or a control character. It is matched in one line, `ixtrace.Verifies(t, "FR-001-AC-1", "FR-001-AC-2")`: the name, the first argument and each string in double quotes, without comments, line breaks and a trailing comma. The `pattern` must match all of it. It binds its ids to the top-level test function around it, also from inside a function literal (`t.Run`, `f.Fuzz`, `defer func() { ... }()`). The same text in a string, a raw string or a comment binds nothing. The engine names no function of its own, so a call through another import name matches no form and is not reported | Test |
| FR-051-AC-108 | A Go call through the name that the `template` of a `go_call` form calls, but which the `pattern` of no such form matches whole, binds none of its ids, readable ones included. In a test it yields one finding in `CoverageReport.diagnostics` under reason `marker-id-not-literal` at FR-057 severity `warning`, naming the file, the line, the test and the first argument that cannot be read: a constant, a variable, a field, a concatenation, a spread list, a string with an escape, a value that is not an id, or a first argument that is no identifier. A call that is itself the operand of `go` or `defer` binds nothing and yields the same finding, naming the statement. In a function that is no test, and in a function literal outside every function, a call that names this function or matches the form binds nothing and yields `function-not-evidence` (AC-44) instead, one per call | Test |
| FR-051-AC-109 | A `trace_tags.implements` form for Go declares `syntax: comment`; module load rejects a Go form without it, naming the form. The candidate is one `//` comment that stands alone on its line in the comment block directly above a function, a method or a package-level type, trailing white space removed, and the `pattern` must match all of it (`//ix:implements FR-001-AC-1, FR-001-AC-2`). In a group `type ( ... )` the block above a type belongs to that type, and the block above the keyword belongs to the type only when the group holds one. A pattern that matches a part of the line binds nothing and yields the `partial-implements-syntax-match` warning of FR-062-AC-25. A `/* */` comment, a trailing comment, a block that a blank line parts from the declaration, a comment in a body, and one above a `package`, `import`, `var` or `const` declaration, a field or a test bind nothing | Test |
| FR-051-AC-110 | A `.go` file that the `go` command ignores by its folder or name is removed by rule 4 of the Source walk and counted in `excluded_source_files`: one below the code root in a folder named `vendor` or `testdata`, or with a folder or file name that starts with `_`. Files of other languages in these folders are read. A generated Go file (`// Code generated ... DO NOT EDIT.`) and a file with any build constraint are read | Test |
| FR-051-AC-111 | A Go file with a syntax error anywhere, a function body included, yields no symbol, no binding and one diagnostic, and is listed as unread (AC-81), because a missing `}` can hide the functions after it. The other files are read. Valid Go that the grammar does not know is such an error: tree-sitter-go 0.25.0 cannot parse a call of `new` with a value (`new("a")`, Go 1.26) nor a method with type parameters (`func (r *R) Map[T any](x T) T`, Go 1.27), so a file that holds either is unread | Test |
| FR-051-AC-112 | The work to extract one file and to bind its tags grows in proportion to its size: a file with twice as many sibling declarations, each on lines of its own and with its own comment block and tag, takes about twice as many steps, in every language. This holds too where each test compares a call with an `expected` or `oracle` value, where one Rust module holds all the textual `Implements:` lines, and where each shell comment block holds an id range. No step for one of these declarations goes through the declarations, comments or lines that stand elsewhere in the file. Limits: a span is whole lines and holds what is nested in it, so with many declarations on one line, or with declarations nested in each other, the work grows faster than the file; and a Rust test whose expected value comes from a helper is compared with every function that shares words with that helper. | Test |
| FR-051-AC-113 | (PLAT-3192) A Rust test-kind symbol's run state is the most restrictive of its own attributes, those of every enclosing `mod`, `impl`, `fn` and block, inner attributes (`#![cfg(..)]`) of the file and of an enclosing body, and the `mod name;` declarations that reach its file, followed across files and `#[path]`. A file that several declarations reach takes the least restrictive of them. A `cfg` predicate is evaluated three-valued: `test`, `true`, `all()` are true; `false`, `any()` are false; `not`, `all` and `any` combine them; every other atom is unknown, except that `not(kani)` is true. Under `cfg`, a false predicate means never runs and an unknown one means gated. The predicate of `cfg_attr` decides only whether the attributes it carries apply: when true they apply, when false they do not, and when unknown the item is gated if one of them would restrict it and runs otherwise. So `#[cfg_attr(any(), ignore)]` and `#[cfg_attr(feature = "x", allow(..))]` leave a test running. A `cfg` or `cfg_attr` attribute that cannot be read means gated. A blank line between an attribute and its item does not detach it. | Test |
| FR-051-AC-114 | (PLAT-2746) A C++ GoogleTest instantiation with an empty first argument, such as `INSTANTIATE_TEST_SUITE_P(, Suite, ...)`, does not make its file unreadable: the symbols and tags of the file are those it has with the argument absent. A file that is broken elsewhere is still reported unreadable. | Test |
| FR-051-AC-115 | (PLAT-3192) A C or C++ symbol inside a preprocessor conditional that AC-70 does not decide is `gated`, except where the conditional is the include guard of its file (`#ifndef G` followed by `#define G`). A Rust test in a file that a `Cargo.toml` `[[test]]`, `[[bench]]`, `[[example]]` or `[[bin]]` target with `required-features` names, and in the modules that file declares, is `gated`. | Test |
| FR-051-AC-116 | (PLAT-3357) A module may declare a Rust `trace_tags.markers` form with `syntax: rust_attribute`. It SHALL match the entire written outer attribute directly attached to a function with native `#[test]` in the crate or an inline module scope and bind the trace IDs from its declared capture. A compiler-provided attribute such as `#[doc = "Trace: FR-001-AC-1"]` can carry this form without a procedural macro. Comments, strings, body forms, `cfg_attr` attributes, and markers on other symbols or inherited from helpers SHALL NOT bind this form. Existing ignored and gated test handling still applies. | Test |

> **CR note (PLAT-3357):** AC-116 adds an opt-in binding grammar for projects
> that cannot depend on an attribute macro. Rust attaches a compiler-provided
> outer attribute to the test declaration, giving the extractor an actual
> syntax node. Legacy marker declarations and coverage policy remain unchanged.

> **CR note (PLAT-2537):** AC-73 and AC-74 are new, and AC-67 refers to them. An
> export macro in a class head, `Q_OBJECT` in a class body, or an attribute macro
> before a function made a whole C or C++ file unreadable. Neither grammar expects
> a name in these places, and Quire does not preprocess, so it does not know what
> the name stands for.
>
> The rule rests on the place alone: a word counts as a macro where the language
> allows no further name. That needs no list of library names, and it cannot take a
> type for the declared name, because the declared name is the last one. Spelling
> decides only where the place leaves two words open: in a class head, and between
> a function's name and a macro around its parameters. A wrong choice there would
> list a definition that does not exist, so where spelling does not decide either,
> the definition stays reported.
>
> A file that is read without a fault is not read again. A second reading that
> loses a symbol, a test or a claim is dropped.

> **CR note (PLAT-2550):** AC-75 is new. An `else if` chain of 3000 branches
> overflowed the stack, which ended the process: no file of the tree was
> reported, not even the one at fault. The depth of a valid file is its author's
> choice, so reading has no limit where the result has a bounded size. Nested
> declarations have a limit because each carries the names of all around it, so
> what they yield grows with the square of their depth; 4096 is more than was
> read before. The Python grammar refuses more than some hundred indentations.
> Caller search (FR-099-AC-9, FR-099-AC-22) reads the same files.

> **CR note (PLAT-2536):** AC-71 and AC-72 are new; AC-57, AC-60, AC-62,
> AC-67 and AC-70 refer to them. Two kinds of valid source made a whole file
> unreadable. A C++ header named `.h` was read as C only, and a Unity file whose
> `main` registers a test of another file was refused for that one registration. A consumer that withholds
> evidence while a file is unread then withheld valid evidence, and the author
> could not make the file readable.
>
> The extension does not say which language a `.h` holds, and one header can be
> valid in both. C goes first, so a header that the C grammar reads without a fault
> keeps its symbols and ids. The rest is decided by what each grammar makes of the
> text, without a guess from words. A fault alone does not suffice for a header that
> C reads: a macro in a valid C header can confuse the C grammar, and both grammars
> then list the same definitions. The number of faults decides nothing either: a
> whole namespace that C drops is one fault, as is one harmless macro.
>
> A valid C header can move to C++ in two ways. The C grammar cannot read it at all,
> because of its macros or a C++ section under `#ifdef __cplusplus`; it then gave no
> symbols before. Or C reads it with a fault and C++ finds one more symbol, such as
> a class under `#ifdef __cplusplus`; it then gave its C symbols before, and their
> ids change (AC-57). A header in which C finds a Unity test never moves in the
> second way: the test would be lost without a word, and a class that stays unlisted
> has a warning. In both cases the symbols have the language `cpp` and need a
> `cpp` trace-tag form.
>
> Limit: a valid C header with a fault elsewhere and a guard macro before a call
> with a block (`GUARD` before `foreach(x, xs) { }`) is read as C++, which lists the
> call as a function (AC-67); read as C it gives a warning.

> **CR note (PLAT-2556):** AC-76 to AC-79 are new. For Rust, Python and TypeScript
> the binder matched a form over the whole source text of a test, so a marker that
> was commented out, quoted in a string or written on a nested helper backed a
> criterion, while the advisory of AC-49 said for the same line that a comment never
> binds. Backing can drop where only such text carried an id. The textual
> `implements` forms of FR-062 still read the source text of a production symbol
> (FR-062-AC-12, AC-16); they are scope and never back a criterion.
> AC-82 is new: the full path of the attribute bound nothing, so a tested
> criterion counted as untested (PLAT-2733). AC-83 is new and states for Unity
> what AC-62 already required of a redefined framework macro (PLAT-2608). After
> review, AC-78 also reads a form whose template writes the comment opener: a
> declared `Trace:` form lost every claim, the ones written from its own template
> included. AC-77 gives a `fuzz_target!` the markers of the functions it calls,
> which is where such targets are tagged, and keeps every nested declaration of a
> TypeScript test out, as AC-76 does.

> **CR note (PLAT-2522):** AC-66 to AC-70 are new, and AC-60 and AC-61 are
> more exact. The C and C++ adapters took the last identifier below a
> declarator as the name, so
> `char *lamp_name(int id)` was listed as `id` and a destructor shared its
> constructor's name and id. They also reported every header with the usual
> `extern "C"` guard as unreadable, because the opening and the closing brace
> stand in two separate conditionals. Symbol ids of the affected declarations
> change with their names. Any other split of a brace by a conditional leaves
> the file unreadable, reported by file name and line (AC-9), where it breaks
> the structure of the declarations. A split inside a function body can do that
> too, or can leave the file readable.
>
> An entry of the symbol list is a definition that the file holds, under its own
> name; where that cannot be read there is a warning with file and line. The
> adapters listed a macro call with a block inside a function body as a function
> or a registered test, so a criterion could count as backed by a test that does
> not exist; they listed a misread class head as a function, and every mention of
> a struct as a container. They dropped a comment above a template, a `typedef`
> or variable that defines a struct, an `extern "C"` function or a friend, and a
> framework test without its include, without a word.
>
> C and C++ define no function inside the body of a function, so the adapters
> list none there, whatever the text looks like. The members of a CppUTest group
> now carry the group's name, as members of a class do.
>
> AC-70 covers the literals only. Any other condition depends on the build, which
> the extractor does not know.

> **CR note (PLAT-2994, 2026-12-23):** AC-91 to AC-93 are new and AC-61 names the
> second syntax. C and C++ had no structural marker: every claim was a comment,
> which the compiler does not check. A mark such as `IX_IMPLEMENTS("FR-007-AC-1");`
> is code. Neither grammar can read it in a C++ class body, where it made the
> class unreadable, so the adapters take the marks out of the text before the
> parse. The comment forms stay; which forms a repository has is module data.

> **CR note (PLAT-1667, 2026-12-23):** AC-94 and AC-95 are new. JavaScript
> keeps the language `typescript`, as `.tsx` does: the label names the adapter.
> The reported language decides which tag forms apply, so a language of its own
> would leave every tag unread until each module declared its forms again.
> Generated JavaScript is left out because a bundler writes a whole library on
> one line, and a span is whole lines.

> **CR note (PLAT-2996, 2026-12-23):** AC-96 to AC-99 are new. C# was not read. Its
> markers are attributes, which the compiler checks, so it has no comment form.

> **CR note (PLAT-2995, 2026-12-23):** AC-100 to AC-102 are new. Java was not read. Its
> markers are annotations, which the compiler checks, so it has no comment form.
> AC-103 is new too: the adapter had this recovery for type literals only, and the parser
> now also reports an error in an interface inside a function.

> **CR note (PLAT-2832, 2026-12-23):** An unnamed struct, union or enum that a
> `typedef` defines is a container under the typedef name (AC-60), so a comment
> above it binds (AC-61). It was listed nowhere and its mark was dropped.

> **CR note (PLAT-2648, 2026-12-24):** AC-105 to AC-111 are new. Go was not read. A Go
> test has no place for a mark but its body, so the marker is a call and the tag of
> production code is a directive comment, the form that Go tools use. Go has several
> build variants of one package; all are read, and the path tells them apart. AC-31 has
> an exception for `init`, AC-44 covers a Go call beside a shell marker, and rule 4 of the
> Source walk also removes the Go files that the `go` command ignores.

> **CR note (PLAT-2981, 2026-12-24):** AC-104 is new. A C file with the Unity fixture
> macros `TEST(group, name)` was unreadable as a whole (AC-9).

> **CR note (SWM-981):** C/C++ source support uses independent opt-in grammar
> features, confines comment-form binding to parsed comment nodes, recognizes
> the named GoogleTest registration macros statically, and limits Unity-style
> C `test*` functions to the file that declares them. It performs no build,
> compilation or cross-file test resolution.

> **CR-426 note (PLAT-1914):** QSL source dispatch accepts `.qsl` in addition
> to `.native`. The `.native` extension remains supported for existing trees;
> both extensions use the same line-level declaration adapter, so this does not
> add a second QSL grammar or change declaration parsing.

> **CR-215 note (2026-11-08, PLAT-847, PLAT-912):** only marker forms bind.
> The ruling is to take one advisory pattern rather than quarantine the
> textual-form handling in a module: that handling is called from five or more
> binder functions and reaches the canonical types (a provenance field on
> `VerifiesRelation`, a rewrite list on `SymbolGraph`, census fields), so
> isolating it is a rewrite and fails the ticket's own containment test. The
> narrative, CON-3, AC-6, AC-11, AC-16, AC-19, AC-22, AC-24, AC-28, AC-42 and
> AC-43 now describe the marker path alone, and AC-49 and AC-50 are new. The
> machinery removed is: `TraceLegacyForm` and the model's `legacy` list,
> `id_format` reconstruction from captures, `rewrite_to`, `RewriteSuggestion`
> and the mechanical rewrite path, `TraceProvenance` and the provenance field,
> `SymbolGraph.rewrites`, and the census fields for non-marker forms; FR-050-AC-44
> (the declaration-name census) goes with them. `TraceMarkerForm` and the
> FR-062 `implements` list are unchanged, and the `/// Implements:` doc-comment
> warning of FR-050-AC-62 (CR-209) is unaffected: it is the `implements` list,
> not this one. There is no deprecation window and no compatibility layer.
> The measured input (PLAT-912, `quire-rs` main, 2026-11-08): 1681 canonical
> relations, 291 non-marker relations (`rust-comment-id` 218, `rust-test-name-id`
> 42, `python-docstring-id` 24, `rust-trace-line` 5, `python-comment-id` 2), 192
> of 1478 backed ids (13%) losing all backing (115 `TC` rows, 72 ACs, 5 other);
> `quire-cli` about 196 and `quoin` about 1282 symbols have no marker. CON-4
> states the order of work this implies. Coverage will drop for a repository
> not yet retagged; that is the evidence standard changing and is published
> per repository with the change.
> The id-embedded-in-name shape has no advisory: detecting it would need the
> id reconstruction this change removes.
>
> **CR-215 kind test:** the advisory measured 2045 findings on `quire-rs`
> itself, of which about 730 were change-request and ticket ids (`CR-`, `PLAT-`),
> a bare `AC-` suffix and the like: the generic pattern has no vocabulary. AC-49
> and the Advisory section now admit a token only when its kind is one the
> loaded corpus's trace targets minted; `unmatched_tags` (FR-050-AC-39) and
> `mentions` (FR-077-AC-2) share the test. The model declares which documents
> mint ids, not what the ids look like, so the kinds are read off the minted ids.
> A corpus that minted nothing admits every token. AC-22 also states that the
> `rust_attribute` template is taken from a form of the symbol's own language.

> **CR-206 note (2026-11-08, PLAT-877):** AC-31 is new. The id hashes
> language, path, qualified name and kind and nothing evaluates `#[cfg]`, so
> two cfg-gated variants of one item mint one id and consumers saw one symbol
> where two declarations exist. The same collision also arises from Rust
> trait-impl methods that differ only by generics (`From<A>` / `From<B>`)
> and from Python nested helpers repeated across scopes; the diagnostic
> reports shared identity and does not claim a defect. The ruling is to keep identity and report the
> collision instead of resolving it; per-build-configuration extraction is
> not decided here.

> **CR-211 note (PLAT-333):** FR-051-AC-32 pins, as a requirement, the Rust
> `qualified_name` rule that `ix://agent-ix/quoin/FR-120` binds the Rust emitter
> to (`ix-trace-rs` FR-005 and FR-006). It states what the extractor already
> reports; a divergence found by the fixture is a defect in whichever side
> disagrees with the rule. FR-051-AC-33 is the end-to-end demonstration (E-10)
> that quoin's emitter contract requires one repository to host, and it is where
> the runner's output is compared with the extractor's.

> **CR-410 note (PLAT-1393):** this reverses, for Rust trait-impl methods, the
> CR-206 ruling to keep a shared identity and report the collision. Three
> `impl From<_> for Halt` all minted `Halt::from`, so none was addressable as a
> trace target and each produced a `symbol-id-collision` warning although the
> declarations are distinct. AC-32 now qualifies a trait-impl method as
> `<Type as Trait>::method` and AC-31 no longer lists trait-impl methods among
> the collision causes. Inherent-impl ids are unchanged. The `contains` edge of
> a trait-impl method still starts at the impl target type.

> **PLAT-334 / PLAT-335 note:** the pytest plugin and the vitest reporter are
> specified in their own repositories, `agent-ix/ix-trace-py` and
> `agent-ix/ix-trace-ts`, as `ix-trace-rs` is for Rust. FR-051-AC-47 pins, as a
> requirement, the Python and TypeScript `qualified_name` rules that
> `ix://agent-ix/quoin/FR-120` binds those emitters to; FR-051-AC-48 is the
> end-to-end demonstration (E-10) in which each emitter's output is compared with
> the extractor's. A divergence found by the fixture is a defect in whichever side
> disagrees with the rule.

> **CR-201 note (2026-11-08, PLAT-874):** the build-configuration diagnostic
> `rust-symbols`-off builds emitted per Rust file (and its Python and
> TypeScript twins) is removed. It reached coverage as a successful report
> of roughly 0% backing for a repository whose evidence the binary could not
> read, and AC-9 and AC-10 both read satisfied in that state. Incapacity is a
> property of the binary, so it is now a first-class fact (`unavailable_languages`)
> and measurement refuses: AC-29. AC-9's diagnostic channel is again only for
> files whose own content fails to parse. The CR-177 sentence that an off
> `rust-symbols` yields "a build-configuration diagnostic" is superseded by
> this note. Coverage, trace search and the assurance export refuse the same way: FR-050-AC-59, FR-077-AC-7 and FR-067-AC-8 own those behaviours; AC-29 and AC-30 own the extraction and graph-record halves, and the statement above now says a build may lack an adapter instead of promising all three unconditionally.

> **CR-204 note (2026-11-08, PLAT-876):** the boundary crate
> `crates/quire-rust-extraction` is renamed `crates/quire-code-extraction`
> (lib `quire_code_extraction`): it has wrapped all three grammars since
> PLAT-851 and is no longer Rust-specific. Every reference in this document,
> ADR-0013 and the boundary gates follows the new name; no behaviour changes.

> **CR-189 note (2026-09-28):** three corrections to AC-27 and AC-28, found
> by the code review of CR-187's implementation. None changes what an AC
> requires of a correct engine; each states a clause precisely enough that
> the review's failing probes become tests.
>
> - **AC-28's diagnostic shape.** It said "`TraceDiagnostic`-shaped", while
>   FR-050-AC-50 routes the same finding to `CoverageReport.diagnostics`.
>   There is one finding with one home, so AC-28 now names FR-050-AC-50's
>   shape and says which line it reports: the line the range text itself
>   sits on, which differs from the marker's first line only when a marker
>   is wrapped.
> - **AC-28 and a list continuing past a range.** `// Trace: A..B, C` binds
>   `C`. The range is the inert token, not the rest of the list. Dropping
>   `C` would read as "range reported" while an id the author named
>   explicitly failed to bind.
> - **AC-27's inheritance.** It is resolved at the declaration site. A
>   title-keyed lookup let a running `describe('s')` and a skipped
>   `describe.skip('s')` in one file swap their members' state, in either
>   order. Inheritance reaches test-kind and suite-kind members only; a
>   helper function inside a skipped suite or class stays `ignored: false`,
>   as the AC's first sentence already scopes the flag.

> **CR-176 note (2026-09-20):** CON-1 now carries the method as well as the
> boundary — the extractor classifies syntax from a syntax tree a
> grammar-driven parser library produces — and keeps every exclusion it
> already held, adding three the parse makes worth stating. It stays one row
> so TC-756 and the `FR-051-CON-1` tags in `src/coverage.rs`,
> `src/symbols/trace.rs` and `tests/it/coverage_rollup.rs` keep binding what they
> already bind; splitting the boundary onto its own id would have renamed a
> constraint four live tags name. AC-25 and AC-26 are new. `PLAT-842`; the
> implementation change is `PLAT-843`.
>
> **The question the extractor answers is a syntax question.** "Is this marker
> attached to a test declaration, and to which one" is decided by the shape of
> the declaration, not by the arrangement of its lines — so the answer must be
> read from a tree, and a parser dependency is admitted to read one. The
> ecosystem already holds the rule for a narrower case:
> `ix://agent-ix/quire-cli/FR-025`'s CON-1 admits no grep, regex-only
> classification or hand-written lexer for the Rust-source gates, and
> `quire-qualify` accordingly classifies that repository's own imports and
> `unsafe` loci from `syn`'s tree. That scope is one language in one
> repository, against this FR's three languages in an arbitrary target tree —
> so it is precedent for the reading, not a rule that already covers this
> extraction. This repairs an under-reading rule, not the authored tests.
>
> **Four measurements, one class.** Each is tracked in Linear and mirrored on
> GitHub, and AC-25 cites the GitHub half. `PLAT-14`
> (`agent-ix/quire-rs#459`): a polyglot repository reported
> **zero** `.py` entries in `criteria[].sources` while 509 Python tests passed,
> so its headline `status_lies` and `unbacked_rows` described two of its three
> languages. `PLAT-163` (`agent-ix/quire-rs#424`): a `{n,m}` quantifier in a
> regex literal moved brace
> depth, the file was abandoned, and **6 of 9** reported status lies in that
> audit were manufactured against correct matrix rows. `PLAT-305`
> (`agent-ix/quire-rs#387`): with
> `#[test]` written above `#[ignore]` — the order rustfmt-formatted code writes
> — a tagged test contributed no candidate at all: backed 83/198 with 4 lies
> against 87/198 with 0, nothing else changed. `PLAT-234`
> (`agent-ix/quire-rs#395`): `black` wrapping a
> `@pytest.mark.trace` at the repo's own 88-column limit moved a criterion to
> unbacked, so the formatter changed the coverage number.
>
> **The properties the old CON-1 protected are unchanged and each is stated.**
> Determinism stays AC-10, byte-identical output over an identical tree: a
> grammar decides the same bytes the same way wherever they sit, and all four
> measurements above are cases where the same bytes read differently depending
> on their neighbours. No build stays AC-26, and is why the parser is a grammar
> library: a grammar takes source text and returns a tree, for every language
> the FR names, with the analysed repository's toolchain absent. No type
> resolution and no execution of extracted code stay in CON-1: what a symbol
> *is* comes from the tree; what it *means* is out of scope. Per-file
> degradation stays CON-2 and AC-9, and the **Language adapters** section now
> states what makes a file unparseable, because a grammar returns a tree for
> every input and the trigger is a property of that tree. The same sentence
> requires the diagnostic to name the file and the line the error sits at, and
> AC-9 says so: a criterion that asked only for "a diagnostic" would be
> discharged by one that names nothing, which is the same hollowness as a
> trigger that can never fire.
>
> **Four criteria named the reader rather than the reading, and three are
> restated here.** AC-12 states what a reader of the file observes — a `//`
> inside a string or template literal is content — so it is unchanged and its
> cases still discriminate. AC-14, AC-15 and AC-20 named the machinery
> instead: "the balance check, brace depth, and block-end spans", "a brace …
> never moves the depth", and an opener that "enters string state" which a
> closing delimiter "closes rather than re-opens". A criterion that names a
> mechanism stops being verifiable when the mechanism changes, and TC-1030
> says as much of AC-20 in its own row — it asserts "on the state machine
> directly". Each is reworded to the property its cases actually pin: AC-14
> that one reading decides what is code and every consumer reads that one
> answer, AC-15 that a brace or quote inside a raw string, lifetime, character
> literal or nested block comment is content and the file is accepted, AC-20
> that a triple-quoted body is content wherever its delimiter sits and a
> declaration after it keeps its true container — the half TC-1031 already
> pins. TC-803, TC-804, TC-1029, TC-1030 and TC-1031 keep their ids and their
> bindings — CR-039 and CR-040 measured
> 78 of 140 reported status lies against a single such reader disagreement, and
> that measurement is what these rows exist to keep from recurring.
>
> **AC-15 also gains the property AC-12 already states for TypeScript.** A
> string opened on one line carries its interior to the lines that follow, so
> a `//`, a brace or a quote on a continuation line is content — asserted for
> Rust by `tc804_string_state_carries_across_lines` and, until now, written
> down nowhere. A multi-line `r#"…"#` is the exact shape of CR-040's incident:
> the 33 files that yielded zero symbols each held a JSON fixture, and a JSON
> fixture spans lines. The carry **is** what broke. It stays on TC-804 rather
> than taking a new id, because a Rust test binds here by its name under
> `rust-test-name-id` — a new id would need a renamed test function, which is
> a `src/` edit this change does not make, and the row would otherwise bind to
> nothing and read as a status lie.
>
> **Two criteria bound a scan to a window, and both stand as written.** AC-18
> stops its title scan at the first non-blank text, so a literal beyond that
> window registers nothing; AC-21 mints a container for a `describe(` whose
> `{` falls on a later line and parents nothing to it. **Both are TypeScript
> criteria** — a `test`/`it` registration and a `describe(...)`/`suite(...)`
> one — so they belong to the TypeScript adapter and sit outside the Rust
> scope `PLAT-843` implements. A tree answers both questions without a window,
> so each carve-out becomes a choice rather than a limit — and widening either
> one **changes what a repository's coverage number is**, for every
> repository, which is a measured decision of the kind CR-119 recorded for the
> suite question rather than a consequence of admitting the parser. They are
> therefore unchanged here and named so the reader porting the TypeScript
> adapter finds them: any widening is its own change with its own **[RAN]**
> numbers.
>
> **Where the old statement still lives.** `src/symbols/mod.rs` opens with
> "They are line-structural rather than full parsers", which is the module
> restating this constraint back when the constraint said that. `PLAT-843`
> carries that line with the code it describes; this CR moves the requirement,
> not the implementation.
>
> The parser `PLAT-843` adopts is `tree-sitter`: one grammar per language,
> source text in, tree out, no toolchain and no dependency resolution for the
> analysed repository.

> **CR-177 note (2026-09-20, `PLAT-843`):** AC-10's identity is amended, not
> widened. Raised in `PLAT-842`'s review and deferred here deliberately — a
> criterion written there would have pinned a dependency the repo did not yet
> have.
>
> AC-10 pins **run-to-run** byte identity over an identical tree, and that is
> unchanged. **Cross-grammar-version identity is deliberately not claimed —
> that scope stays closed.** CR-176 made an external grammar library an input
> to the output; a `tree-sitter-rust` bump that changes a node kind, a field
> name, or error recovery moves every downstream number, with no source
> change and no spec change. AC-10's amendment does not promise output stays
> the same across such a bump — it promises the opposite reads as a *tracked*
> event rather than a silent one, by naming the grammar as part of the
> identity byte-identity is claimed *at*: "over an identical tree, at a
> pinned grammar version."
>
> **The dependency path is single-sourced, not per-consumer.**
> `quire-code-parse` re-exports `tree_sitter` itself rather than wrapping it,
> so every consumer (`quire-code-rs`, `quire-rs`, `filament-ide-rs`, and
> later a daemon) reaches the grammar through the same crate rather than
> vendoring their own. This repository reaches that path through exactly one
> dependency, `crates/quire-code-extraction`'s `quire-code-parse` git-rev
> dependency (`ADR-0013`), and `tests/dependency_boundary.rs`'s first test is
> what keeps a second, independently-versioned grammar from reappearing
> anywhere else in this workspace. One path does not by itself mean one
> *version* across every consumer — each consumer resolves the same caret
> ranges against its own `Cargo.lock`, which is exactly why this repo asserts
> its own resolved version rather than trusting the shared path alone. A
> criterion requiring every consumer to resolve the identical grammar version
> would need a cross-repo mechanism this ticket does not build; none is
> written here.
>
> **The feature set is part of the identity too, not only the grammar.**
> `rust-symbols` (on by default, off for `wasm`) decides whether Rust
> extracts *at all* — off, the build records Rust as unavailable and coverage
> refuses (CR-201), a change of orders of magnitude larger than
> any grammar bump. `AC-10`'s row now names this feature alongside the
> grammar for the same reason: an identity claim silent about a variable that
> moves the output this much is not stating its own scope honestly (spec
> review F4).

> **CR-179 note (2026-09-20, `PLAT-868`):** Phase 2's Python leg of `PLAT-851`
> lands — `src/symbols/python.rs` parses over the same `tree-sitter`/
> `quire-code-parse` boundary CR-176/CR-177 adopted for Rust, through the
> same `crates/quire-code-extraction` crate. `CON-1`'s grammar-driven-parser
> clause now holds for two of the FR's three languages; TypeScript's own
> port (`PLAT-869`) is unaffected by this change and lands separately, under
> serial merge windows to keep coverage movement attributable to one
> language port at a time.
>
> **AC-25's Python shape is now bound.** `TC-1880` — a `black`-wrapped
> multi-line `@pytest.mark.trace` decorator, one separated from its `def` by
> a second wrapped decorator, and a wrapped signature — moves from `🚧` to
> `✅`. `decorated_definition`'s own tree-sitter span already includes every
> decorator regardless of how any one of them wraps, closing `PLAT-234`
> (a `black`-wrapped decorator silently moved a criterion to unbacked) the
> same way `PLAT-69`/`PLAT-846` closed the equivalent Rust span defects.
>
> **TC-1029, TC-1030 and TC-1031 keep their ids and bindings, as CR-176
> already said they would** — AC-20's text was reworded there to the
> property these rows pin ("a triple-quoted body is content wherever its
> delimiter sits and a declaration after it keeps its true container"),
> not to the hand-rolled `Quoting`/`scan_line` state machine that property
> used to run through. That machine — the source of the three real defects
> these rows were written against (#274) — is deleted outright by this port,
> as a consequence of parsing correctly rather than a deliberate
> optimisation; each row's own test body is rewritten to prove the same
> property against the tree instead, confirmed red first against a naive
> stand-in that does read a string's embedded content as a declaration (see
> `src/symbols/python.rs`'s own test module).
>
> **Qualified-name construction is unchanged, byte-for-byte** — a
> compatibility surface (`Symbol::compute_id` composes `(language, path,
> qualified_name, kind)`), not a style choice this port is free to clean up.
> In particular: only a `class` is a scope (a `def` never becomes a
> container for its own nested `def`s, unlike Rust's own `PLAT-845`); a
> qualified name never carries the module prefix, only class nesting joins
> with `.`; and the `#407` unittest-`TestCase`-base detection stays bounded
> to a single-line, top-level class header with module-top-level-only import
> tracking — widening either is an identity change reserved for its own
> ticket, not a free byproduct of the tree-sitter port.
>
> `python-symbols` is promoted to the default Cargo feature set by this
> change (it was wiring-only and off by default under `PLAT-851`, since no
> adapter used it yet) — `cargo build`/`cargo test` with no flags keeps
> extracting Python symbols exactly as the pre-port scanner always did,
> mirroring `rust-symbols`. It stays gated (rather than unconditional) so the
> `wasm` build can still opt out: `tree-sitter-python` carries the identical
> C-toolchain cross-compilation problem `rust-symbols`'s own `ADR-0013`
> documents.

> **CR-119 note (2026-08-24):** AC-21 is new. `agent-ix/quire-rs#273`, epic
> `agent-ix/quire-rs#264`.
>
> `describe(…)` blocks group tests and registered **no symbol themselves**, so a
> trace tag on a suite header had nothing to attach to. The nearest enclosing
> symbol was the file's own module container — a container spanning line 1 to
> EOF, which localises nothing. The header now mints a `Container` named by its
> registered title, and the registrations inside it are parented to it.
>
> **A suite parents without naming.** A registration's qualified name is its
> registered title — stated in this FR's body, not in AC-3, which is about
> classification — and qualifying it through the enclosing suite would
> change the identity of every test in the ecosystem that sits inside a
> `describe(`. The scope stack therefore carries two axes — what a scope is
> *called*, and whether members are named *through* it — and a class still
> qualifies its own members inside a suite.
>
> **`context` is refused on measurement.** Across `~/dev`: 1,699 `describe(`
> registrations with a quoted title in 103 repository roots, **zero** `suite(`,
> **zero** `context(`, and five lines beginning `context.` that are method calls
> on an object of that name. Mocha's alias would put the `.modifier` chain in
> front of the one shape it cannot distinguish from a suite, for no occurrence
> it would recover. `suite` is admitted at zero occurrences because it collides
> with nothing.
>
> **The bind semantics are declared as UNCHANGED, and that is the load-bearing
> half.** A suite is a grouping, not evidence, so a tag on a suite header mints
> no `verifies` relation and the suite is not a `binding_census` candidate.
> #273 recommended the opposite — that a suite-level tag bind on behalf of its
> contained tests — so the recommendation was **run**. **[RAN]** over the 241
> repositories `scripts/corpus.py` enumerates, with `Container` moved into
> `binds_trace_ids()`: rows backed 5,039 → 5,526 (+487), `untracked_symbols`
> 1,085 → **3,961** (+2,876), census candidates 25,358 → 43,260, the rust
> binding ratio 44.41% → **28.05%**, and `low-symbol-binding` firing on 13 more
> repositories that did nothing wrong. Six ids bound to nothing per row
> recovered. The widening cannot reach a suite without reaching **every**
> container, the file's module included — CR-061's "manufacture backing out of
> prose", measured. A suite-level tag that binds needs a kind that is neither
> `Container` nor `TestFunction`, which is a change to the
> `binds_trace_ids`/`carries_implements` complement, and that belongs to
> `agent-ix/quire-rs#312` along with its census question.
>
> **What this change moves, ecosystem-wide, is one ratio and it moves the wrong
> way.** **[RAN]** same 241 repositories, same binary but for this change: rows
> minted 20,023 → 20,023, rows backed 5,039 → 5,039, every diagnostic count and
> every `binding_census` identical — and `coverage.implements examined`
> 49,855 → **51,340** (+1,485 suite containers across 93 repositories), a
> denominator growing while its value does not.
>
> **#273's two worked examples are not both this defect, and one is not this
> defect at all.** `agent-ix/agent-cli-daemon` reads **0 backed of 119** here,
> under this change, and under the `Container`-binds experiment as well: its
> census is 127 candidates / 0 bound and it fires `no-symbol-bound` plus six
> `section-matches-nothing`, so its matrix does not mint the ids its tags name
> and no attachment fix can reach it. Under the experiment it gains 24 bound
> symbols and **29 `untracked_symbols`** — every recovered tag names a row the
> declaration never minted. `agent-ix/ix-ui` does move under the experiment
> (0 → 57 of 181, with 20 untracked) and not under this change. Recorded because
> the ticket cites both as the same defect.

> **CR-115 note (2026-08-24):** AC-20 is new. `agent-ix/quire-rs#274`, epic
> `agent-ix/quire-rs#264`.
>
> The Python adapter entered string state only when a triple-quote **started**
> the trimmed line. Two failures then compounded on the same literal, in
> opposite directions. `FIXTURE = """` does not start its line, so the scanner
> never entered string state and read the literal's **body** as code, inventing
> declarations the program does not contain. The **closing** `"""`, which does
> start its line, was then read as an **opener** — and everything after it
> swallowed into a string that never ended, losing every real declaration in the
> rest of the file. Because the state oscillated, the scope stack resumed stale,
> so declarations after a desync were attributed to whichever class was open
> when it began.
>
> **What the number counts.** Declarations — `class`, `def`, `async def` — that
> the shipped adapter's own symbol table holds, diffed against `ast.parse` over
> every `.py` under the ecosystem corpus (excluding `worktrees/`, `.venv*`,
> `site-packages/`, `node_modules/`; files `ast` cannot read are skipped).
> Comparison is by multiset, and both
> namings are reported because the engine mints the qualified one: `bare` is the
> declaration's own name, `qualified` its dotted path through enclosing classes.
>
> The gap between the two axes is the misattribution mode: declarations present
> under the wrong container, which a bare-name comparison cannot see.
> Named example from the ticket, verified: `test_update_simple_version`
> (`py-project/tests/test_deps.py:464`) really lives in `TestTomlModification`
> and was reported under `TestTomlParsing`.
>
> **Measured against the engine, not a reimplementation.** #274's own figures
> moved three times because each was produced by a port of the state machine,
> and the ports disagree exactly where the original is wrong (#309). The
> comparison uses `quire_rs::symbols::extract_file` itself, run twice over one
> file list — once before the change, once after.
>
> **What did not change.** Scope is popped by indentation alone, so a
> declaration nested inside a block that is itself nested keeps the wrong
> qualifier. The one remaining instance is:
> `workflow-plugin-sdk/tests/test_schema.py:69-75`, a function-local
> `class EmptyModel` at column 8 inside a test method, capturing a nested
> `async def handler` at column 12 — reported as
> `TestSchemaGeneration.EmptyModel.handler` where `ast` says
> `TestSchemaGeneration.handler`.
>
> An earlier draft of this note named `if not TYPE_CHECKING:` at column 0 as
> the instance. That is the same defect CLASS and a real one, but it is not
> what the residual row counts. Both old and new scanners produce it
> identically, so it predates this change.
> It is not folded in here, because a fix that widened this one until the
> residue vanished would stop being a statement about triple quotes.
>
> **Not a tokenizer.** The adapter is line-oriented by design (FR-051's
> indentation-structural model) and stays so: one left-to-right byte pass per
> line, no allocation, no lookbehind, carrying a single `Quoting` value across
> the line boundary.
>
> **No gate measures it**, and an earlier draft of this note claimed
> the Criterion perf gate does. It does not: that gate is not in
> `make ci`, and the CI `perf` job runs `--bench parse --bench load`, neither of
> which touches `src/symbols/`. No bench exercises the adapter at all.

> **STD-228 implementation note (2026-10-21):** The Criterion regression band
> is checked by the Rust `quire-perf-gate` tool. Its bench scope is unchanged.
>
> Measured by hand instead — 199,800 lines through `extract_file`, twenty
> passes: 0.85/0.90/0.93s before, 0.94/0.94/0.97s after, **about +6%**. Inside
> the 10% band the retired claim invoked, but stated as a measurement rather
> than as a gate that would catch a regression, because none would.

> **CR-093 note (2026-08-22):** AC-19 is new — the binder says what it looked
> at. `agent-ix/quire-rs#227`, epic `agent-ix/quoin#197`.
>
> The engine already had both numbers. It walks every candidate in order to
> match it, so it knows how many it examined and how many bound, and it reported
> neither. On a corpus whose tag convention matches no declared pattern that
> silence is the whole defect: the rows those symbols verify come back unbacked,
> and unbacked is exactly what a missing test looks like.
>
> **What the number counts:** evidence symbols in `agent-ix/filament-ide-rs` at
> the time of the measurement — **1,292 Rust candidates, 0 bound**,
> reported as `Coverage: 555/2389 rows backed (23%)` and nothing else. The two
> declared conventions both missed: `fn tc_NNN_` against a pattern with no
> separator (fixed in `spec-artifacts-process#59`), and 643 `/// Tracing:` lines
> against a declared `Trace:` keyword. Establishing that took a controlled
> experiment — copy the module, widen one regex, re-run, diff the census — to
> learn something the engine had observed and discarded.
>
> **Three published SpecReviews were built on it.** SR-150, SR-151 and SR-152 in
> that repository cite coverage figures computed under the broken match, and one
> carried a finding — "TC-441/TC-446 are status lies" — as an open corpus-policy
> question across all three. They were not lying; the tool could not read the
> line their proof sat on.
>
> **`bound` counts symbols, not relations**, and the distinction is load-bearing.
> The question is "could the binder read this repository's convention at all",
> and one test carrying five ids is no more evidence of that than one carrying a
> single id. Counting relations would let a handful of heavily-tagged tests hide
> a thousand unreadable ones.
>
> **A container and a production function are not candidates.** CR-061 settled
> that only leaf evidence binds; counting the symbols that were never eligible
> would put every repository's census at a fraction of 1 and make the number
> meaningless in the ordinary case — which is the failure mode this AC exists to
> end, one layer over.
>
> **Not `untracked_symbols`.** That reports symbols that bound to an id no row
> declares — symbols that *matched a pattern*. A symbol matching no pattern was
> invisible to every output surface, which is why the count had to be new rather
> than derived.

> **CR-084 note (2026-08-20):** AC-18 is new. The TypeScript adapter registered
> **no symbol at all** for a curried registration — `it.skipIf(cond)(…)` and
> `it.each([…])(…)`, the conditional and parametrised forms both vitest and jest
> ship — and for any registration whose title wrapped onto a later line, which is
> simply how either is formatted past the line width.
>
> AC-3 named "TypeScript `test`/`it` registrations" and said nothing about
> modifiers, currying, or multi-line calls. There was no acceptance criterion to
> violate, which is why this survived: the regex matched the shape its author had
> in mind, and the shapes it did not match were indistinguishable from a file
> containing no tests.
>
> **The consequence is worse than a missed tag.** With no symbol, there is
> nothing for a legacy comment id *or* a canonical `trace(…)` call in the body to
> attach to — so migrating a repo to the canonical form would not have fixed it.
> The test runs, passes, and binds nothing, silently and always in the direction
> that loses coverage. Same class as CR-036/037, CR-040 and #68.
>
> **Measured before deciding the shape**, per this repo's rule that a count
> decides whether a finding is a rule problem or a corpus problem: across the 239
> `~/dev` repositories, curried registrations whose title carries a trace id number
> **one** — `typesetter/tests/ToleranceTaxonomy.test.ts:69`. This is a
> latent-authoring-trap fix, not coverage recovery, and it is scoped accordingly:
> a bounded forward scan over the lex `parse` already holds, no new abstraction,
> and no fixture change. TC-943 embeds that one real line verbatim.
>
> The scan **stops at the first non-blank text** rather than hunting for a quote.
> A scan that hunted would name a test after an unrelated string further down the
> argument list, and a wrong symbol name is worse than none: it binds a tag to the
> wrong requirement instead of visibly binding nothing.
>
> One limitation is deliberate and asserted rather than chased: `lex_line` drops
> content carried in from an unterminated template literal, so a title written
> inside a multi-line template registers nothing — the pre-CR-084 outcome, and
> preferable to registering a wrong name.

> **CR-090 note (2026-08-21):** the three gaps CR-084 shipped with are closed
> (`agent-ix/quire-rs#214`). The widened grammar — whitespace between the
> identifier/modifier chain and `(`, and an unbounded `.modifier` chain, where
> the old regex allowed exactly one `\.\w+` and no whitespace — was unpinned;
> TC-961 pins each admitted edge and each boundary that stays closed. CR-084's
> "no fixture change" left the scanner verified only through the crate-private
> `parse()`; the fixture `tests/fixtures/symbols/typescript/registration.test.ts`
> now carries every widened form plus the negative shapes, and TC-958/TC-960
> exercise them through `extract_tree` — the path every consumer uses. The
> CR-084 pair's legacy doc-comment tags migrate to `#[trace]` (TC-798's too),
> per FR-051-CON-3's direction of travel. No criterion changes.
> (Allocation note: TC-959 is skipped.)

> **CR-180 note (2026-09-20, `PLAT-882`):** CR-176's own note named two
> window carve-outs — AC-18's bounded title scan and AC-21's same-line `{`
> requirement — as decisions belonging to the TypeScript adapter's own port,
> to be widened only as "its own change with its own **[RAN]** numbers," not
> as an incidental consequence of adopting a parser. This closes both,
> measured, not assumed:
>
> - **AC-18's window is gone**, because there is no scan left to bound: a
>   tree-sitter `call_expression`'s `arguments` field names the true first
>   argument directly, regardless of how many lines the call spans. What
>   replaces it is a different, narrower requirement — a registration must
>   carry a second (callback) argument, or it registers nothing — which is
>   what every real registration in this adapter's own fixtures already has,
>   and is what the old window accidentally also enforced for a title with no
>   callback written far enough down the file to exceed it.
> - **AC-21's same-line requirement is gone**, for the identical reason: the
>   tree, not a same-physical-line text check, decides whether a
>   `describe(...)`'s callback is a suite's own body.
> - **A third edge widens as a direct structural consequence of the same
>   change**: whitespace before a modifier chain's `.` (`it .skip(...)`) is
>   now admitted, because tree-sitter reads it identically to `it.skip(...)`
>   — real TypeScript does too — where the old regex's own boundary
>   coincidentally rejected it (see `src/symbols/typescript.rs`'s own docs for
>   the mechanism).
>
> **[RAN]**, over the two corpora carrying this ecosystem's TypeScript
> (`quire-rs`, `filament-ide-rs`, per the PLAT-882 differential report): all
> three widenings recover **zero** real registrations or re-parented
> containers — no title beyond the old window, no wrapped `describe(` call,
> and no whitespace-before-`.` chain exists anywhere in the measured corpus.
> The decision is made and stated, not deferred, because tree-sitter cannot
> selectively reintroduce these three specific limitations without hand-rolled
> checks that would themselves be exactly the kind of textual heuristic this
> port exists to retire — but the measurement is recorded here precisely so a
> future widening elsewhere is not mistaken for this one having been assumed
> safe rather than checked.
>
> Two **narrowings** ride along with the same change (PLAT-882 PR #481 review
> finding F8), stated here for the same reason rather than left implicit in
> code:
>
> - The callback-argument requirement above is stricter than CR-084's own
>   window in one direction: `it.todo('x')` and `test.skip('name')` — a
>   registration call with only a title and no callback — registered under
>   the old regex (whose own scan had no notion of "how many arguments",
>   only "is there a quote within N lines") and register nothing here.
> - `mint_arrow_const_declarators` mints every arrow-valued declarator in a
>   comma-separated `const`/`let`/`var` statement (`const a = () => {}, b =
>   () => {}`), where the old regex's single capture group matched only the
>   first.
>
> **[RAN]**, same two corpora, by a targeted pattern search rather than the
> full symbol-level reconciliation the three widenings above got (that
> reconciliation already accounts for every symbol either way, so a
> non-zero count here would already have surfaced as an unexplained delta
> in the differential and did not): the no-callback shape matched **zero**
> times across both repositories including `quire-rs`'s own fixtures; the
> comma-separated multi-declarator-arrow shape matched **zero** times
> single-line, which is the only form the pattern search covers — a
> multi-line instance of that specific shape (a genuinely uncommon way to
> write it) cannot be ruled out by this search the same way the callback
> check can, so that half is reported at lower confidence than the rest of
> this note.

> **PLAT-866 note:** `mint_arrow_const_declarators` mints only a declarator whose value is
> an arrow function, so `const parse = implementing("FR-007-AC-3")(text => text)` — a call
> expression — minted nothing and a wrapper had no symbol to bind. AC-51 mints the
> declarator whose initializer is a wrapper chain, by shape alone, so a production
> function written as a constant can carry a structural `implements` scope. It adds
> production Function symbols to the symbol table of a TypeScript tree that writes such
> curried calls; no corpus count was measured, and the census counts evidence symbols only.

> **CR-061 note (2026-08-16):** AC-17 is new. `trace::bind` skipped every
> symbol that was not a `TestFunction`, so a trace tag attached to anything else
> bound nothing — and three whole verification *methods* could never back a
> matrix row however they were tagged. CR-058 measured this by tagging them and
> re-running: TC-577 (a criterion bench), TC-579 (a `fuzz_target!`) and TC-502
> (a shell audit) stayed unbacked, and were marked 🚧 with the reason inline as
> the least-wrong option and explicitly not a resolution.
>
> The guard's real rule is **leaf evidence**, and the two things it must exclude
> are excluded for two different reasons. A **container** would let a `mod tests`
> block inherit every marker nested inside it — the original FR-051 reason, and
> still right. A plain **function** is production code, whose doc comments in
> this repository routinely cite the acceptance criteria they implement; binding
> those would manufacture backing out of prose, which is a far larger error than
> the one being fixed. A bench and a fuzz target are neither: each is a leaf
> artifact that exists to verify something and runs in CI.
>
> This was preferred to declaring `Benchmark` and `Fuzz` in the module's
> CR-041 `no_source_symbol` vocabulary. That mechanism exists for methods that
> **cannot** produce a symbol — an agent eval, a person reading code — and
> withdraws the accusation while leaving the row unbacked. A bench *is* a
> symbol; saying otherwise to quiet the report would be false, and would change
> verdicts for every repository on `spec-artifacts-process`.
>
> Two adapter facts fall out of it. A criterion bench carries no attribute — it
> is an ordinary `fn` that `criterion_group!` *registers* — so the registrations
> are collected in the same pass and the named top-level functions are promoted
> afterwards. And `fuzz_target!` declares no `fn` at all, so those files
> previously yielded **no symbol whatsoever**; the invocation now mints one whose
> span starts at line 1, because a `#![no_main]` fuzz-target file declares
> exactly one entry point and its header is that entry point's annotation block.
>
> Two constraints worth recording, because "tag the test harder" is the obvious
> wrong first move for anyone who hits this:
>
> - A `//!` module header binds nothing. The declared legacy forms match `//`
>   and `///`; `//!` matches neither. TC-579's tag was written there and bound
>   nothing even after the span reached it.
> - `/// NFR-002-AC-4 / TC-577` binds `NFR-002-AC-4` only. The declared list
>   separator is a comma, so a `/`-separated pair drops its second id in
>   silence. Filed separately against `spec-artifacts-process`.
>
> **TC-502 is not resolved by this.** A shell audit is not a Rust symbol:
> `language_of` reads `.rs`, `.py` and `.ts`/`.tsx`, so `.sh` is never opened
> and no widening of the binder reaches it. It stays 🚧 with its note corrected
> to name the actual blocker, and the shell-language question is filed
> separately. Closes agent-ix/quire-rs#126.

> **CR-043 note (2026-08-14):** Canonical markers and legacy forms read their
> ids by different rules. `marker_ids` comma-splits a marker's argument list, so
> `#[trace("TC-001", "FR-007-AC-1")]` binds both ids; `legacy_id` returned
> capture group 1 whole, so `// Trace: FR-001-AC-1, FR-001-AC-2` bound the first
> and silently dropped the rest. Nothing was lost by a bug — the ids were never
> *read*.
>
> **[RAN]** Across the ecosystem corpus, legacy comment lines carrying a list
> bound only their first id, spanning every declared legacy shape and all three
> languages; `quoin`'s status lies had this one cause (agent-ix/quoin#65).
>
> **The engine alone could not fix it, contrary to the filing.**
> agent-ix/quire-rs#68 stated that no module needs to re-declare anything.
> Verified against real input, that is false: `Trace:\s*(ID)` matches once and
> stops at the comma, so capture group 1 is *already* a single id and splitting
> it moves nothing. Both halves are required — the declared patterns widen their
> id group to a list, and the engine splits it where `marker_ids` already does.
> AC-16 states the engine half; the module half lands in
> `spec-artifacts-process`.
>
> **`id_format` is deliberately excluded.** `rust-test-name-id` renders `TC-{1}`
> over a function name, which cannot carry a list. Splitting a rendered id would
> be dead code with future risk, so the template path is unchanged.
>
> Fixing the grammar rather than splitting the comments is the point:
> agent-ix/quoin#73 split quoin's 24 onto their own lines and that was the right
> repo-local fix, but the form reads naturally and the corpus keeps writing it. A
> grammar that silently means less than it says is the same failure shape as
> CR-040 and the `describe(` binding.
>
> Closes agent-ix/quire-rs#68.

> **CR-040 note (2026-08-13):** The Rust adapter carried the whole class of
> defect CR-039 had just removed from the TypeScript one, and it was **live**.
> `brace_delta` modelled a string as "text between unescaped quotes" and a char
> literal as "text between apostrophes". Rust breaks both: `r#"…"#` is a raw
> string where `\` escapes nothing and `"` is content, `&'a str` is a lifetime
> and not an open quote, and block comments **nest**.
>
> **[RAN]** 33 of this repo's own source files — every one holding a `r#"…"#`
> JSON fixture — were rejected as `unbalanced braces` and yielded **zero**
> symbols, so every trace tag in them bound to nothing. Measured against the
> repo's own matrix, that alone accounted for **78 of the 140 reported status
> lies** (agent-ix/quire-rs#60): backed rows went 144/907 → 306/907 and lies
> 140 → 62 with no matrix edit at all. The matrix was not overclaiming; the
> adapter could not see the tests.
>
> AC-15 gives the Rust adapter the same single-pass lexer AC-14 gives the
> TypeScript one, taught the four Rust-specific forms. A lifetime is
> distinguished from a character literal by a closing quote in one of the only
> two positions a literal can put one — decidable without parsing, because a
> lifetime is never followed by a quote that soon.
>
> Recorded as a measurement, not a triage: the remaining 62 lies are what
> agent-ix/quire-rs#60 is actually about.

> **CR-039 note (2026-08-13):** CR-036 and CR-037 each fixed one place where a
> line-structural adapter met a multi-line construct and silently produced
> **zero** symbols for the whole file. Both were found by measurement rather
> than by reading, because the failure is invisible from the source: the file
> parses, its tests pass, its trace tags are present and greppable, and every
> one of them binds to nothing.
>
> The cause was structural, not local. Three functions each derived "am I inside
> a comment, a string, a template?" by slightly different rules —
> `check_balanced` and the declaration scan carried state across lines,
> `brace_delta` re-derived quote state per line, and `block_end` restarted from
> `ScanState::default()` at the declaration index. AC-14 collapses them into one
> lexer pass per file whose per-line output — code text plus brace delta — every
> consumer reads. Agreement between them is now structural instead of
> incidental.
>
> **Measured while doing it:** the `block_end` restart is **not reachable**
> through `parse`. Every declaration matcher is `^`-anchored, so a line whose
> code begins mid-construct never presents a declaration to match, and the
> restart therefore always began in the state the carried lex would have given
> it. The refactor removes the hazard rather than a live defect — recorded so
> the next reader does not go looking for the failing corpus case.
>
> Closes agent-ix/quire-rs#62.

> **CR-037 note (2026-08-13):** Found by running `gap-analysis` over
> `spec-artifacts-process` with the new coverage path — two tests differing only
> in signature wrapping bound differently, and the matrix reported a status lie
> for the wrapped one.
>
> The Python adapter ends a suite at the first line indented no deeper than the
> declaration. Black wraps any `def` over the line limit, and the closing
> `) -> None:` sits at the declaration's **own column**, so the span ended there
> — one line short of the docstring, which is exactly where the trace tag lives.
> The suite is consumed by parenthesis depth first, then by indentation.
>
> This is the same defect class as CR-036 in the TypeScript adapter: a
> line-structural reader meeting a formatter-produced multi-line construct. Both
> fail silently and in the direction that loses coverage, which is why each is a
> stated acceptance criterion now rather than a property of whichever shapes a
> corpus happened to contain.

> **CR-036 note (2026-08-13):** The TypeScript adapter's comment stripper scanned
> raw characters, so a `/*` inside a literal opened a block comment that never
> closed. Every line after it was stripped, the braces could not balance, and
> `check_balanced` rejected the file — which under FR-051-CON-2 means the file
> yields **zero** symbols and every trace tag in it binds to nothing.
>
> The failure is silent by construction. The file is valid TypeScript, its tests
> run and pass, and its tags are present and greppable; only the symbol graph
> knows they attached to nothing. It was found in `quoin` by a coverage rollup
> that scored a correctly-tagged file 0/2, after one git refspec —
> `` `fetch = +refs/heads/*:refs/remotes/origin/*` `` — in a template literal.
> AC-12 makes string-awareness a stated property rather than an accident of
> which characters a corpus happened to contain.
>
> **Carried across lines, and that is not a detail.** The first fix tracked quote
> state per line, which handles a single-line literal and *not* the form the
> corpus actually writes — the refspec sits on a continuation line of a multi-line
> template, where a per-line scanner has already forgotten it is inside a literal
> and re-opens the block comment one line later. The file was rejected exactly as
> before. A template literal is the only TS/JS string form that can span lines, so
> it is the only one carried; a `'` or `"` left open at end of line is a malformed
> line, not a continuation. TC-799 covers the continuation form.

> **CR-213 note (2026-11-08, PLAT-362):** `language_of` read three
> extensions, so `scripts/audits/check_no_shared_mutable.sh` (TC-502), a shell
> audit that enforces a `Static` row, was never opened and could mint no symbol.
> The tree holds four `.sh` files (three in `scripts/audits/`, plus
> `scripts/check_property_purity.sh`). CR-061 widened what binds but could not
> reach a language the extractor does not read. Ruled (PLAT-362 option 1;
> research on PLAT-390): add the language rather than declare `Static` in
> `no_source_symbol`, which would change verdicts for every repository on the
> module and withdraw an accusation the code does not earn.
>
> **Parser.** The shell adapter parses with `tree-sitter-bash` (MIT, within
> `deny.toml`'s allowed licences), not a hand-written line lexer: shell's
> quoting, heredocs, `$( )` and `case` patterns are exactly the lexer class
> CR-039 and CR-040 paid for and PLAT-843/868/882 removed. The grammar enters
> through the PLAT-911 boundary: a `bash` feature of `quire-code-parse`
> (`quire-code-rs`), forwarded by `quire-code-extraction` under
> `shell-symbols`, which `check_tree_sitter_boundary.sh` already polices. No
> CON-1 exception is needed.
>
> **Entry point.** The file is the entry point (AC-37) because a shell audit
> declares no function that *is* the test. It is minted for every `.sh` file so
> that extraction depends on no module data (AC-19, AC-23); the module's
> `entry_paths` glob decides only whether it may bind (AC-38), so a production
> script never becomes evidence, for the reason CR-061 kept plain functions out.
> A marker that does not bind is reported (AC-44) because a misplaced audit or a
> glob typo would otherwise leave its `Static` row unbacked in silence. The tag
> is a comment, so it is declared as a `markers` entry: FR-051-CON-3 admits
> marker forms only, and a shell marker is one.
>
> **Cross-repo.** The implementation also needs a change in `quire-code-rs`:
> `quire-code-parse` must add the `bash` feature (tree-sitter-bash) before
> `quire-code-extraction` can forward it under `shell-symbols`.
>
> **Ordering.** `SourceLanguage` is closed and the grammar is
> `deny_unknown_fields`, so an engine that predates this change rejects a module
> declaring a shell form at load; the engine release must precede the module
> release. The qualified-name spelling here (function name; `entry_point`) is the
> shell row for quoin FR-120's per-language table.
>
> **TC-502 flips** when the engine and module ship **and** this repo's
> `check_no_shared_mutable.sh` header carries the declared marker (it carries
> prose today) under a declared `entry_paths` glob covering `scripts/audits/`.
> TC-050 and TC-203 were removed in the same change: the scripts they name
> (`check_unsafe_comments.sh`, `verify_cookiecutter_inheritance.sh`) no longer
> exist, and TC-203 was a byte-equality check against an external baseline.

### QSL adapter (VER-74)

The extractor SHALL read a file whose extension is `.native` through a line-level QSL adapter and
report it as language `qsl`. It mints one `declaration` symbol per declaration head, as
[FR-094](./FR-094-formalizes-relation.md) defines, and nothing else: no function, container or
entry point. A declaration symbol binds no `verifies` and no `implements`; the only relation it
carries is `formalizes`. The adapter uses no syntax-tree library and adds no dependency.

### Lean source inventory

The source walk SHALL recognize eligible regular `.lean` paths after the
normal exclusions and ignores, and record them in its Lean source inventory
without reading their contents. Lean theorem links come from the compiler
export defined by [FR-094](./FR-094-formalizes-relation.md). Existing source
adapters and coverage consumers continue to operate when a Lean export is
absent.

> **CR-423 note (2026-11-22, PLAT-1793):** Spec-only; no code or corpus changed here. The
> extractor's walk (`src/symbols/mod.rs`, `extract_tree_scoped`) uses the `ignore` crate with
> its defaults, so behaviour depended on the machine: `.gitignore` is honoured only inside a
> git work tree (`require_git` is on), the user's global git ignore file is read, and a
> symlinked directory is silently not entered. A symlinked file is read today
> (`Path::is_file` follows it), so AC-54 *changes* that case. None of this was reported, so
> extraction could differ per machine with no diagnostic. The corpus walk
> (`src/corpus/walk.rs`) does **not** match the new rules: it sets `require_git(false)` and
> `follow_links(false)` (FR-024-AC-5) but also enables `git_exclude` and `parents` and leaves
> the global ignore file at its default, so it consults `.git/info/exclude`, ancestor files at
> any depth and the user-global file. Aligning the corpus walk is not decided here.
>
> **Rule 3 changes repository behaviour.** The code walk reads ancestor ignore files today
> without bound. Two earlier drafts bounded them at the nearest `.git` ancestor and then at a
> caller-given boundary; review showed the first lets an unrelated enclosing repository (a
> home dotfiles repo ignoring `*`) change a tree's result, and that no consumer (quire-cli,
> quoin-quire) passes anything but `scope` or resolves a repository root, so the second
> parameter had no consumer. The boundary is therefore exactly the existing code root and the
> interface is unchanged. **Consequence:** a committed ignore file above a deliberately
> scoped subdirectory no longer applies: scoped to `packages/x`, a repo-root
> `.gitignore` entry `packages/x/node_modules/` stops removing those files, which are now
> extracted. A repository wanting that exclusion states it in an ignore file at or under the
> scope, or in a declared `source_exclude`.
> The non-configurable template-tree prune (rule 1) already exists and is preserved, not
> added. Silent loss to an ignore file is closed by the `ignored_source_files` count, on the
> existing `quire coverage` report; no new consumer or API is introduced. Symlinks are
> diagnosed last, from link metadata alone, because classifying by target would make the
> diagnostic depend on whether the target exists; documented scope exclusions win over the
> symlink warning (lead ruling on SR-319 FND-002). The report member is owned by FR-050-AC-69.
>
> AC-31 already reports colliding ids, including Rust `#[cfg]` variants, and is sufficient for
> reporting. The unstated part was attribution: the symbol table hands every id of a
> collision to the first record (`symbol_table.rs`, `verifies.remove(symbol.id)`) and an empty
> list to the later ones; AC-56 states the per-declaration outcome that fails it. AC-57 keeps
> identity and position separate (the Symbols section makes line a non-identity attribute) and
> states what a stale marker actually does. Exact versus parent ids (FR-077-AC-6), mention
> versus claim (FR-077-AC-1/2, AC-49/50), ignored tests (AC-27) and duplicate status ids
> (FR-050-AC-23) are already covered and not repeated. Per project rule, each of AC-54..57
> lands with a declarative corpus case, `issue_ref` `PLAT-1793`, a healthy control and absence
> assertions; that is implementation work.

## Dependencies

- **Upstream**: [FR-050](./FR-050-declarative-coverage-computation.md) (the declared trace-tag grammar), [FR-045](./FR-045-filament-core-extraction-engine.md) (record shapes, id and dedup conventions), [NFR-006](../non-functional/NFR-006-determinism.md) (determinism discipline)
- **Downstream**: the coverage rollup ([FR-050](./FR-050-declarative-coverage-computation.md)), the `gap-analysis` semantic review, and filament-core knowledge-graph ingestion consume the symbol graph; [FR-065](./FR-065-controlled-corpus-contract.md) (the corpus's L2 localisation level reads `binding_census.unbound_example` from this extraction)
- **Companion deliverables (outside quire-rs core)**: the canonical markers imply per-language support packages — a pytest plugin registering the `trace` marker, a lightweight Rust no-op proc-macro crate, and an npm helper for vitest/jest — separate deliverables following the separate-workspace-crate pattern (ADR 0010 placement precedent); this FR specifies only the static parsing contract the extractor holds them to
- **Emitter owners**: `FR-001` in `agent-ix/ix-trace-py` (pytest plugin) and in `agent-ix/ix-trace-ts` (vitest reporter) now own the emitter requirements, as `ix-trace-rs` does for Rust; FR-051-AC-47 and FR-051-AC-48 are this repository's extractor-side companions to them (`ix://agent-ix/quoin/FR-120`).
