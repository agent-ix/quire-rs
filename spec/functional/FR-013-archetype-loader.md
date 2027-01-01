---
id: FR-013
title: "Archetype Loader: Filesystem-First, Sync-Agnostic"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-001"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-001"
    type: "implements"
    cardinality: "1:1"
---

> **CR note (STD-228, 2026-10-21):** The no-network-client dependency
> inspection now runs through `deny.toml` cargo-deny bans over the all-feature
> graph. The filesystem-only requirement is unchanged; the former Cargo.lock
> grep audit is retired.

> **CR note (render removal — 2026-06-04):** The render/templating feature is
> **removed** from `quire-rs` (no backward-compatibility layer). The loader is now
> **schema-only**: it no longer parses or registers MiniJinja templates and no longer
> reads `template_ref`. Manifest entries reference their schema by `schema_ref` /
> `frontmatter_schema_ref`; a `template_ref` field is ignored at load (and rejected
> by the unified shape, [FR-031](./FR-031-unified-archetype-shape.md)). The Behavior and acceptance criteria below are
> updated to the schema-only contract. See `spec.md` §2bis.

> **CR note (module-dir repoint — 2026-06-15):** The default search root moves
> from `~/.ix/schemas/` to **`~/.ix/filament/modules/`**, and the env override
> gains a preferred name `IX_FILAMENT_MODULES_PATH` with the legacy
> `IX_SCHEMA_PATH` retained as a back-compat alias (read only when the new var
> is unset; superseded by the 2026-11-08 CR below, which reads both). This aligns the engine with the single directory that `quoin`
> (via `@agent-ix/ts-plugin-kit`) materializes installed Filament modules into,
> so one install serves both the CLI and the engine. The change is additive and
> non-breaking: explicit `load_from`/`load_module` paths are unaffected, and
> `IX_SCHEMA_PATH` keeps working. The Search-path section and AC-1 below are
> updated; no new AC is added (the alias is exercised by AC-2/AC-8).

> **CR note (closed module set — 2026-09-06, agent-ix/quire-rs#405):** The
> search path above is **additive at every level**: `IX_FILAMENT_MODULES_PATH`
> adds roots, and the default `~/.ix/filament/modules/` remains reachable, so a
> module materialized at a pinned revision AND installed in the ambient root is
> loaded twice. Resolution is first-wins, so which copy answered a given
> document is not decided by the pin, and the ~90 `DuplicateModuleName` /
> `DuplicateArchetype` lines that say so are indistinguishable from noise. A
> measurement made this way produces a verdict it cannot attribute to a
> contract revision. This CR adds a **closed** entry point,
> `Registry::load_module_set(module_roots)`, which consults neither the
> environment nor the default root; the Search-path section gains a
> "Closed module set" subsection and AC-15..AC-17. Additive and non-breaking:
> `load_from`, `load_module`, `from_env` and `from_default` are unchanged.

> **CR note (search-path union and loud manifest failure — 2026-11-08,
> PLAT-106 / PLAT-323):** Two behaviours change. (1) The 2026-06-15 rule that
> `IX_SCHEMA_PATH` is read only when `IX_FILAMENT_MODULES_PATH` is unset is
> withdrawn: both variables are read and unioned (preferred first), and the
> default root stays in the set, so the engine resolves the same roots as
> `quire-cli`'s scoped `validate`. Roots split on the platform separator.
> (2) A module whose `manifest.yaml` exists but fails to parse (including an
> unknown key at any level, as from a newer engine) is a fatal
> `QuireError::ManifestError` naming the module, its declared version and the
> offending key, from every filesystem and inline constructor, strict or not.
> It is no longer demoted to an advisory `failures()` entry that leaves an
> empty model. Unknown top-level keys are refused; keys owned by other tools
> (`manifest_version`, `grammars`, `doc_kinds`, `nav`, `depends_on`,
> `state_schemas`) are declared opaque. A missing `manifest.yaml` is unchanged
> (AC-13). Adds AC-18 and AC-19.

> **CR note (presentation rows are not types — 2026-11-09, PLAT-277 F4):** An
> `archetypes:` entry that declares no quire-owned key is a Filament
> presentation row. It is no longer registered as an accept-anything type, so a
> document typed with its name is now unknown, and it no longer collides with
> the same-named `artifact_types:` entry of its own module. Adds AC-20 and
> AC-21.

> **CR note (ISO AC/CON artifact removal — PLAT-1966, 2026-11-26):** The
> `spec-artifacts-iso` provider removed standalone AC and CON archetypes on
> 2026-06-16 because acceptance criteria and constraints are carried in FR
> documents. Its current manifest registers six normative ISO artifact types
> (FR, NFR, StR, US, IT, TC) and three module utility types (`master-requirements`,
> `index`, `Glossary`). FR-013-AC-2 requires the six normative types and permits
> the utility types; the historical eight-type list is no longer normative.

## Description

`quire-rs` SHALL load archetypes from the **local filesystem**. The engine has no network calls, no Filament API client, and no required runtime services. Whatever populates the local directory tree (Filament sync, hand-authoring, git checkout, an unzipped distribution tarball) is outside the engine's concern.

### Search path

The engine resolves archetype roots from, in priority order:

1. Explicit `Registry::load_from(paths: &[&Path])` constructor argument.
2. The roots of `IX_FILAMENT_MODULES_PATH`, then the roots of the legacy `IX_SCHEMA_PATH` alias — both are read when both are set, each a platform-separator list of directories (PATH-style).
3. Default: `$IX_HOME/filament/modules/` (`~/.ix/filament/modules/` when `IX_HOME` is unset). It is appended after the environment roots, never replaced by them.

Each path entry is treated as a directory containing one or more **module roots**. The engine walks one level deep to discover modules.

### Module layout (convention)

Each module root SHALL match the existing `spec-artifacts-*` shape:

```
<module-root>/
├── manifest.yaml           # artifact_types: [...] (and/or object_types: [...])
└── schemas/
    └── <name>-frontmatter.schema.json
```

The `manifest.yaml` is the authoritative entry point. It enumerates archetypes; each entry references its schema by relative path (`schema_ref` / `frontmatter_schema_ref`). The loader does NOT auto-discover schemas from the filesystem layout — every archetype is explicitly declared in a manifest so authoring is intentional. (Templates and `template_ref` are removed with the render feature.)

### Public API

```rust
pub struct Registry { /* ... */ }

impl Registry {
    pub fn load_from(paths: &[&Path]) -> Result<Registry, QuireError>;
    pub fn load_module(module_root: &Path) -> Result<Registry, QuireError>;
    pub fn load_module_set(module_roots: &[&Path]) -> Result<Registry, QuireError>;  // closed: no env, no default
    pub fn from_env() -> Result<Registry, QuireError>;        // IX_FILAMENT_MODULES_PATH / IX_SCHEMA_PATH then default
    pub fn from_default() -> Result<Registry, QuireError>;    // ~/.ix/filament/modules/ only

    pub fn archetype(&self, name: &str) -> Option<&CompiledArchetype>;
    pub fn archetype_names(&self) -> impl Iterator<Item = &str>;
    pub fn module_names(&self) -> impl Iterator<Item = &str>;
}
```

### Search root vs. single module

`Registry::load_from(paths)` treats each entry in `paths` as a **search root** whose direct children are candidate module directories (one level deep). `Registry::load_module(module_root)` treats its single argument as a **module directory** — `manifest.yaml` MUST live directly under it, and no siblings are inspected.

Callers that have already resolved a specific module path (e.g. a CLI receiving `--module <path>`) SHALL use `load_module` rather than promoting to the parent and calling `load_from`. Promoting to the parent silently exposes every sibling directory as a candidate module, which is both surprising and a path-safety concern when the argument is user-controlled.

### Closed module set

`Registry::load_module_set(module_roots: &[&Path])` SHALL load **exactly** the
module directories named, in the order given. Each entry is a module directory
in the `load_module` sense — `manifest.yaml` MUST live directly under it, and no
sibling under its parent is inspected.

What distinguishes it from the constructors above is what it does NOT consult:
neither `IX_FILAMENT_MODULES_PATH` / `IX_SCHEMA_PATH` nor the default
`~/.ix/filament/modules/`. Those are **additive** everywhere else in this
requirement, which is correct for a machine that installs modules once and reads
them everywhere, and wrong for a caller whose answer must be attributable to the
revisions it pinned: a module present both at its pinned path and in the ambient
root is loaded twice, and first-wins decides which copy answers. An empty
`module_roots` therefore yields an **empty registry**, not the ambient one — a
fallback here would reintroduce the ambiguity the entry point exists to remove.

Naming the same module directory twice is the caller repeating itself, not an
ambiguity: repeats are skipped by canonical path and emit no diagnostic. Two
**different** directories declaring the same module name still collide and still
diagnose — that is a real ambiguity in the declared set, and the caller is the
only party who can resolve it.

A program that asks several questions about one closed set names the set with
each of them, and compiling its schemas is most of the time of such a program.
The process SHALL therefore keep the result of the last closed sets and give it
again for a later load of the same set, in whatever order its roots are named. A
kept result SHALL be used only while every file and directory below the roots is
the same, compared by name and content and not by time or size. The result is
then the one that a new load gives, so nothing but the time differs. A set with a
link, with an entry that is neither a file nor a directory or cannot be read, or
with more than 20,000 entries or 64 MiB is loaded each time.

A consumer that resolves user-controlled path strings (e.g. a CLI receiving a
repeatable `--module <PATH>`) SHALL state its resolution order in `--help`, so a
caller can tell whether a declared set adds to or replaces the ambient one
without running an experiment.

### Compiled archetype surface

`CompiledArchetype` SHALL expose the parsed `body_extraction` DSL for object types as a public field/accessor (`body_extraction: Option<ExtractionDsl>` and `fn body_extraction(&self) -> Option<&ExtractionDsl>`). The DSL is populated from the same parse pass that validates it at load time ([FR-011-AC-6](./FR-011-body-extraction-dsl.md)/7/8), so downstream `extract()` callers do NOT need to re-read `manifest.yaml` to drive the extractor.

### Files that a module names

A module's files are the files below its root. The manifest and the schemas of a
module name files by path: `manifest.yaml` itself, `frontmatter_schema_ref`, the
`schema` of a reference-form `data_schema` and of `record_validation`, each
`clause_sets` and `crosswalk_sets` entry, a `$ref` under the module's own schema base, and the path
of a `file:` URL that the validator reads for an inline `data_schema`.

The loader SHALL read every such file through one function, which follows every
symbolic link and SHALL refuse a path that ends outside the canonical module
root, with a message that holds `path '<reference>' leaves the module root`,
where `<reference>` is what the module wrote. A manifest key that is not a plain
relative path SHALL be refused in the same way: absolute, starting with a URL
scheme and `:` (with or without `//`, so also a drive letter), starting with
`\`, or holding a `..` segment with either separator. The one
exception is a `frontmatter_schema_ref` that names a file of another module of
the load, below.

A directory is a module directory when it has an entry named `manifest.yaml`,
whatever that entry is or ends at. The manifest is then read by the rules of this
section, so a link to a directory or to nothing is judged like any other, and the
module is not passed over.

A path that ends inside the root at something that is not a regular file (a
directory, a pipe, a socket or a device) SHALL NOT be read. What names it fails,
as for a file that cannot be read, and the load does not wait for the other end
of a pipe.

A module `$ref` under the module's own schema base is a URL. What follows the
base is joined to the directory of the schema file that the manifest names, and
the joined path SHALL be refused in the same way when it is absolute (a `/`
follows the base) or holds a `..` segment with either separator. The refusal of
a `$ref` under the base quotes the `$ref` as the module wrote it, fragment
included, and not the joined path. A scheme or a
leading `\` after the base is refused that way only when that schema file is at
the module root. In a directory below it, both are part of a file name, and a
name that is no file there is refused under
[FR-069](./FR-069-semantic-module-contract-at-load.md) as naming no shipped file.

A `$ref` URL under no schema base of the module is not a module path and is
refused under FR-069, naming the URL. The exception is a `file:` URL that the
validator reads for an inline `data_schema`: its path SHALL be refused, with the
same message, only when it ends outside the module root, and one that ends inside
is read. The reference that such a refusal quotes is the URL that the validator
resolved, which for a relative reference under a `file:` `$id` is the joined URL.

A refusal SHALL NOT show, and SHALL NOT depend on, what is at the target, also
when a file of the module, or a directory on its path, becomes a link while it is
read. A link that ends
inside the root, with a relative or an absolute target, and a module root that
is itself a link, load as before. The extension of the file that a clause set
link ends at selects its parser.

A module may use a frontmatter schema of another installed module. The engine
reads no record of what is installed, so an installed module is one that the same
load reads: a module directory below a search root of the load, or one that is
named in the same closed set. The order in which the load reads them makes no
difference. `load_module` names one module, so there every reference that leaves
that module is refused.

Such a `frontmatter_schema_ref` is one or more `..` segments and then the names
of folders and of the file, separated by `/`, with no further `.`, `..` or empty
segment and no `\` or `:`. The loader SHALL follow it from the canonical root of
the module that has the reference. The first folder on the way that is, with
every link followed, the root of an installed module decides which module is
meant. When that is another module, the loader SHALL read the rest of the
reference as a file of that module, by the rules of this section: a path that
ends outside the root of that module is refused, also when it ends in the module
that has the reference or in a third one. A `$ref` of the schema is read from the
module that has the schema file, and is refused when it ends outside it.

The loader SHALL refuse every other reference that leads up, with the message and
the silence about the target that this section requires: one that meets no
installed module, or first its own. A link of a module that ends in another
module is refused too, because only the text of the reference can name another
module. No other key names a file of another module.

A frontmatter schema and a reference-form schema read no `file:` URL
(FR-069). Neither does a schema that has no module root: an inline module
(`from_inline_parts`) and an object type that a caller hands to the extraction
API. A schema that the caller of `compile_schema` gives as its own belongs to no
module, and the `file:` URLs it names are read.

### Path-safety diagnostic

Path-safety violations raised by consumers (CLIs, services) that resolve user-controlled path strings before calling the loader SHALL be expressed as `Diagnostic::PathTraversal { argument, path, reason }` (with `PathTraversalReason::{DotDotSegment, SymlinkEscape, EscapesModuleRoot}`) rather than as per-consumer parallel `PathSafetyViolation` enums. The engine itself does not currently emit this variant — it is provided so the diagnostic vocabulary stays centralized in `quire-rs`.

### Load-time work (amortized)

For each archetype the loader SHALL:

1. Parse the JSON Schema document and compile it into a runtime validator (e.g. `jsonschema::options().build()`).
2. Cache the (validator, metadata, optional `body_extraction` DSL) tuple as a `CompiledArchetype` keyed by archetype name.

Templates are NOT parsed or registered (render is removed). Per-validate and per-extract operations SHALL NOT re-read disk and SHALL NOT re-parse schemas. Load cost is amortized over the process lifetime (see [NFR-007](../non-functional/NFR-007-load-cost-amortized.md)).

### Error model

- A manifest entry whose `schema_ref` does not exist on disk: `QuireError::ArchetypeLoadError` with file path and reason. The loader continues with other archetypes and aggregates errors.
- A schema document that is itself malformed JSON Schema: `QuireError::ArchetypeLoadError` with schema path and parse error.
- A missing search path entry on disk: warning diagnostic (not a fatal error) — empty modules are valid.

### Path-handling edge cases

- A search path entry that is a **file, not a directory**: warning diagnostic; entry is skipped, other entries process normally.
- A search path entry whose **read permission is denied**: warning diagnostic with `errno`; entry is skipped.
- **Tilde (`~`) expansion**: the loader SHALL expand a leading `~/` or `~` to the user's home directory before resolving. No mid-path tilde expansion.
- **Environment variables** in `IX_FILAMENT_MODULES_PATH` / `IX_SCHEMA_PATH` entries are NOT expanded — entries are taken literally after splitting on the platform path separator (`:` on Unix, `;` on Windows).
- **Duplicate entries** in the search-path env var (same canonical path appearing more than once): the loader SHALL deduplicate before walking; modules are loaded at most once per canonical path.
- **Symlink loops**: the directory walker SHALL maintain a `visited` set of canonical paths and break cycles. Cycle detection emits a warning diagnostic; the cyclic branch is skipped.

### Concurrency model

- `Registry` is `Send + Sync`. Cloning a `Registry` is reference-counted (cheap, `Arc<Inner>`-style) — clones share underlying `CompiledArchetype` instances.
- A `Registry` is immutable after construction. To change the active archetype set, construct a new `Registry` via `load_from` and drop the previous one. Outstanding references to the previous `Registry`'s `CompiledArchetype` keep it alive until the last reference drops.
- `Registry::load_from(...)` SHALL NOT mutate any global state; multiple registries may coexist in the same process.

### WASM feature: filesystem-free loader

The crate exposes an additive Cargo feature `wasm` that drops the `jsonschema/resolve-file` activation, allowing `quire-rs` to compile against `wasm32-unknown-unknown` (where `url::Url::to_file_path` is unavailable). Under `--no-default-features --features wasm`:

- `Registry::load_from`, `load_module`, `from_env`, `from_default` remain available but degrade to whatever filesystem the host exposes (typically none under `--target web`).
> **CR note (render removal — 2026-06-04):** AC-15 originally documented a 3-arg `from_inline_parts(manifest_yaml, schemas, templates)` with a `templates` map keyed by `template_ref`. With the render feature removed, the real signature (`src/registry.rs`) is 2-arg — no `templates` param, no `template_ref`.
- Callers SHALL use `Registry::from_inline_parts(manifest_yaml, schemas)` (and the strict variant `from_inline_parts_strict`) to build a registry from an in-memory module blob — no filesystem access. `schemas` is a `BTreeMap<String, String>` keyed by the manifest's relative-reference strings (`frontmatter_schema_ref`).
- Diagnostics and per-archetype failure aggregation behave identically to the filesystem loader; missing entries in the `schemas` map surface as `ArchetypeLoadFailure` with reason `"inline schema '<ref>' not provided"`.
- Cross-file `$ref` resolution is unavailable under `wasm` (consistent with [FR-002-AC-7](./FR-002-schema-validation-pipeline.md)'s existing rejection).

This is an additive amendment — the default (native) build is unchanged. `cargo check --features python` and `cargo check` continue to include `resolve-file`. Verified by `cargo check --no-default-features --features wasm --target wasm32-unknown-unknown --lib`.

### File-race assumptions

The loader assumes the upstream sync tool (canonically `ix-cli`, see Appendix A in `spec.md`) writes files **atomically** — i.e. writes to a temp path and renames, never in-place. The loader does NOT acquire file locks. If a non-atomic writer modifies files during load, partial-read errors surface as `QuireError::ArchetypeLoadError` for the affected archetype; the rest of the registry loads normally.

## Configuration Dimensions

The build configurations this requirement is stated over. Declared as a table so
quire-rs FR-061 mints one **combinatorial obligation** for the space and quoin
FR-035 can say which pairs a run actually reached — the prose above says the
same thing and nothing could measure it.

| Dimension | Values | Excludes |
|-----------|--------|----------|
| features | default, python, wasm | features=default & target=wasm32 |
| target | linux, wasm32 | features=python & target=wasm32 |

Both exclusions are facts about the code, not conveniences. `default` activates
`jsonschema/resolve-file`, whose path calls `url::Url::to_file_path` — absent on
`wasm32-unknown-unknown`, which is the entire reason the `wasm` feature exists.
`python` activates `pyo3/extension-module`, which links against a host
interpreter that a wasm32 target does not have.

So of the six pairs the dimensions describe, **two cannot exist** and the
obligation is over the remaining four. Declaring them is not tidiness: demanding
coverage of a combination that cannot be built makes the target permanently
unreachable, and an unreachable target is one nobody acts on.

## Change Records

> **CR (2026-12-30, PLAT-3524):** a closed module set that did not change is
> compiled once per process and adds AC-34 and AC-35. A package for one law loaded
> the same 22 modules 21 times.

> **CR (2026-12-24, PLAT-2562, schema of another module):** defines an installed
> module as one of the same load, lets a `frontmatter_schema_ref` name a file of
> one, confined to the root of that module, amends AC-24 and adds AC-32 and AC-33.
> The first version of the section refused every such reference, although an
> installer accepts them (Quoin FR-019-AC-11).

> **CR (2026-12-23, PLAT-2562, review findings):** defines a module directory by
> the presence of a `manifest.yaml` entry, states what a `$ref` and a `file:` URL
> refusal quote, extends the race rule to directories, states what happens to an
> entry that is not a regular file, amends AC-25 and AC-26 and adds AC-30 and
> AC-31. A linked manifest that ended at nothing or at a directory was passed
> over.

> **CR (2026-12-23, PLAT-2562):** adds "Files that a module names" and
> AC-24 to AC-29. The loader followed a manifest reference, a linked file and a
> `file:` URL in a schema to any file of the machine, and put its content in the
> output contract and in messages.

> **CR (2026-11-29):** AC-4 measures a synthetic corpus generated by the bench,
> in place of manifests and schemas copied from other repositories.
> AC-5 states what `tests/it/no_hidden_recompile.rs` shows; no tracing or
> strace audit of the load path exists.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-013-AC-1 | `Registry::from_env()` with `IX_FILAMENT_MODULES_PATH` and `IX_SCHEMA_PATH` unset and no `~/.ix/filament/modules/` returns a registry with zero archetypes and no error. | Test |
| FR-013-AC-2 | Pointing `IX_SCHEMA_PATH` at a path containing `spec-artifacts-iso/spec_artifacts_iso/` produces a registry with the six normative ISO artifact types (FR, NFR, StR, US, IT, TC) all loaded and `archetype("fr")` returns Some. Other module utility archetypes may also load. | Test |
| FR-013-AC-3 | A manifest entry referencing a missing `schema_ref` path produces a `QuireError::ArchetypeLoadError` listing the bad path; other archetypes in the same module load successfully. | Test |
| FR-013-AC-4 | A Criterion bench named `bench_registry_load` measures cold `Registry::load_from(&[corpus_path])` of a synthetic corpus generated before timing (28 artifact types and 87 object types in 5 modules, `benches/support/load_corpus.rs`) and reports a one-time cost (target: under 100 ms median, aligned with NFR-007-AC-1). A test confirms every type in that corpus loads with no failure and no diagnostic. | Test |
| FR-013-AC-5 | After `Registry::load_from(...)`, `validate_document` against a loaded archetype returns the same result after the module's source directory has been moved away from disk. | Test |
| FR-013-AC-6 | The all-feature cargo-deny dependency audit confirms `quire-rs` has no `reqwest`, `hyper`, `tonic`, or other network-client crate in its dependency graph. | Inspection |
| FR-013-AC-7 | A test creates a symlink loop (`a → b → a`) inside a search path and asserts the loader completes with a warning diagnostic and skips the loop. | Test |
| FR-013-AC-8 | A test sets `IX_SCHEMA_PATH="~/foo:~/foo"` (duplicate canonical path) and asserts modules under `~/foo/` are loaded exactly once. | Test |
| FR-013-AC-9 | A test confirms `Registry: Send + Sync` (compile-time bound assertion via a generic helper function). | Test |
| FR-013-AC-10 | A test sets a search-path entry that points to a regular file (not a directory) and asserts the loader emits a warning and processes remaining entries normally. | Test |
| FR-013-AC-11 | After `Registry::load_from(...)` (or `load_module`), `CompiledArchetype::body_extraction` (field) and `body_extraction()` (accessor) return `Some(ExtractionDsl)` for object types that declared `body_extraction:`, and `None` for archetypes that did not. The returned DSL is the same parsed value validated at load time. | Test |
| FR-013-AC-12 | `Registry::load_module(module_root)` loads exactly the named module (the directory containing `manifest.yaml`) and does NOT walk siblings under `module_root.parent()`. A test places a real module sibling alongside the target and asserts the sibling is not loaded. | Test |
| FR-013-AC-13 | `Registry::load_module(module_root)` against a directory with no `manifest.yaml` returns a registry with zero modules and a single `ArchetypeLoadFailure` describing the absent manifest; sibling directories are not promoted. | Test |
| FR-013-AC-14 | `Diagnostic::PathTraversal { argument, path, reason }` is a defined variant of the (internal) `Diagnostic` enum. A unit test constructs the variant and asserts both human (`Display`) and JSON (`to_json`) renderings carry the variant name, argument, path, and reason discriminator, covering all three `PathTraversalReason` values. | Test |
| FR-013-AC-15 | A `Registry::load_module_set` run over an exact set of module directories, each declared once, emits no `DuplicateModuleName` and no `DuplicateArchetype` diagnostic — including when a directory holding a second copy of those same modules by name exists alongside. Naming one module directory twice in the same set loads it once and emits no collision diagnostic. | Test |
| FR-013-AC-16 | The declared set is closed, not preferred: with modules `{base, extra}` declared, the archetype `extra` contributes resolves and a document declaring it validates; with `{base}` declared, that archetype does not resolve. | Test |
| FR-013-AC-17 | `Registry::load_module_set` consults neither `IX_FILAMENT_MODULES_PATH` / `IX_SCHEMA_PATH` nor `~/.ix/filament/modules/`: a module present only outside the declared set is not loaded, and an empty declared set produces an empty registry with no path diagnostics rather than the ambient module set. | Test |
| FR-013-AC-18 | With `IX_FILAMENT_MODULES_PATH` and `IX_SCHEMA_PATH` both set, the resolved search roots are every root of the first, then every root of the second, then the default module root; neither variable replaces the others or the default root. | Test |
| FR-013-AC-19 | A module whose `manifest.yaml` carries an unknown key (nested under `traceability:` or at the top level) makes every `Registry` constructor that reads it, search-root and named, strict and tolerant, return a `QuireError::ManifestError` naming the module, its `version` and the key; keys owned by other tools (`manifest_version`, `grammars`, `doc_kinds`, `nav`, `depends_on`, `state_schemas`) still load. | Test |
| FR-013-AC-20 | A module that declares the same name in both `archetypes:` and `artifact_types:` or `object_types:`, the `archetypes:` row being a presentation row (AC-21), loads one registry entry for it and emits no `DuplicateArchetype`. If that same-named `archetypes:` row itself declares a quire-owned key (AC-21), it is a second declaration: `DuplicateArchetype` is emitted naming the module twice and the `artifact_types:`/`object_types:` entry is the active one. The same name declared by two different modules still emits `DuplicateArchetype`. | Test |
| FR-013-AC-23 | (PLAT-2901) A `manifest.yaml` that gives a key twice in one mapping, at any depth, by the rule of [FR-006](./FR-006-frontmatter-with-fallback.md) for equal keys, is refused with an error that names the key and both lines, also where the repeated key is an entry of a map. Two equal kinds in `kind_targets` drop their declaration alone (FR-049-AC-15). A clause-set YAML file with a repeated key is refused in the same way. | Test |
| FR-013-AC-21 | An `archetypes:` entry that declares no quire-owned key is a presentation row and is not registered: `Registry::archetype` returns `None` for its name, exactly as for an undeclared name, while a real `artifact_types` entry of the same module still validates documents. The quire-owned keys are the validation parts (`frontmatter_schema_ref`, `data_schema`, `body_extraction`, `grammar_ref`), the FR-031 carry-over keys (`allowed_links`, `roles`, `defaults.id_pattern`, `has_plugin`, `construct`), `provides` (FR-106) and the retired fields (`required_sections`, `variants`, `template_ref`). An entry that declares any of them stays registered as before, and one with a retired field is still refused with an `ArchetypeLoadFailure` (FR-031-AC-5). | Test |
| FR-013-AC-22 | A search root that exists and cannot be listed or entered, and a module directory below it whose permissions hide whether it has a `manifest.yaml`, make every search-root `Registry` constructor return an error that names the directory. A module is never passed over in silence. A search root that does not exist is reported as before. | Test |
| FR-013-AC-24 | For each of `frontmatter_schema_ref`, `data_schema.schema`, `record_validation.schema`, `clause_sets` and `crosswalk_sets`, a reference that is absolute, starts with a URL scheme and `:` (`file:///x`, `file:/x`, `file:x`, `http:x`, a drive letter), has a `..` segment (AC-32 states the exception) or a leading `\`, or is a link, a chain of links or a linked directory that ends outside the module root, gives one failure that names `path '<reference>' leaves the module root`. No failure or diagnostic holds anything of the target, the archetype or set does not load, and the module's other archetypes load. | Test |
| FR-013-AC-25 | A `$ref` or `$dynamicRef` that reaches outside the module root (a `file:` URL, a relative reference under a `file:` `$id`, a linked sibling file) fails the archetype and names the reference. The failure is the same whatever the target holds, and, for a URL, when there is no target. The refusal of a `$ref` under the module's schema base holds `path '<$ref>' leaves the module root`, quoting the `$ref` as written. | Test |
| FR-013-AC-26 | A `manifest.yaml` that is a link ending outside the module root (at a file, at a directory or at nothing) fails the load with `QuireError::ManifestError` holding `path 'manifest.yaml' leaves the module root`, and nothing of the target, both for `Registry::load_module` and for a search-root load. A `manifest.yaml` that is a link to nothing or to a directory inside the root fails the load with a `QuireError::ManifestError` too. | Test |
| FR-013-AC-27 | A module loads when its manifest, a schema, a schema directory, a clause set and a `$ref` target are links that end inside the root, with relative and absolute targets, and when the module root is a link. A clause set link is parsed by the extension of its target. | Test |
| FR-013-AC-28 | A module schema file that is replaced by a link to a file outside the root while the module loads never gives a registry that holds the content of that file. | Test |
| FR-013-AC-29 | A `file:` URL in the `data_schema` of an inline module, or of an object type handed to the extraction API, is not read: the load or the extraction reports a failure that holds nothing of the file. | Test |
| FR-013-AC-30 | A directory on the path of a module file that is replaced by a link to a directory outside the root, while the module loads or between the check of a path and its open, never gives the content of a file outside. | Test |
| FR-013-AC-31 | Where a manifest key or a `$ref` names a pipe, a socket or a directory in the module, or a link to one inside the root, the load returns without waiting on it, what names it fails, and the module's other archetypes load. A `manifest.yaml` that is a pipe or a directory fails the load with a `QuireError::ManifestError`. | Test |
| FR-013-AC-32 | A `frontmatter_schema_ref` `../<folder>/<file>` that names a file of another module of the same load gives an archetype that validates by that schema, for a search-root load and for a closed set, whichever of the two modules is read first, also when two modules name each other's files, when the folder of the other module is a link, and when the file is a link that ends inside that module. A `$ref` of that schema to a sibling file is read from the other module. When the module has no such file, the archetype fails, and the failure names the reference. | Test |
| FR-013-AC-33 | A `frontmatter_schema_ref` that leads up is refused as in AC-24, with nothing of the target in a failure or diagnostic, when it ends in a folder that is no module of the load (also when that folder has a `manifest.yaml`), in the search root itself or in the module that has the reference; when it goes through another module of the load and leaves it by a `..` segment or a link, also into a third module of the load; and in every `load_module`. The same reference under `data_schema.schema`, `record_validation.schema`, `clause_sets` or `crosswalk_sets` is refused in every load, and so is a link of the module that ends in another module of the load. A `$ref` of a schema of another module that ends outside that module fails the archetype in the same way. | Test |
| FR-013-AC-34 | A second load of the same closed set in one process compiles no schema again and gives the same modules, also when the roots are named in another order. | Test |
| FR-013-AC-35 | After any change below a root (a file changed with its size and time kept, added or removed, a directory renamed) the set is loaded again. A set with a link in it is loaded each time. | Test |

## Dependencies

- **Upstream**: [StR-001](../stakeholder/StR-001-single-rust-engine.md); requires [FR-001](./FR-001-render-dispatch.md)
- **Downstream**: [FR-012](./FR-012-archetype-parity-suite.md), [FR-014](./FR-014-module-activation.md) (module activation builds on this loader)
