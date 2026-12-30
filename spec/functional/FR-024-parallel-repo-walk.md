---
id: FR-024
title: "Parallel Repository Walk + Parse (load_repo)"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/stakeholder/StR-005"
    type: "implements"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-005"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-025"
    type: "requires"
    cardinality: "1:1"
---

## Description

`quire-rs` SHALL provide `load_repo`, a function that walks a directory tree, parses every markdown file it finds into a `QuireDocument` ([FR-005](./FR-005-parse-document-api.md)), and returns the collection together with per-file diagnostics. This is the Rust home for the work currently done sequentially in `filament_parser/loader.py`.

### Public API

```rust
pub struct LoadedDocument {
    pub path: PathBuf,
    pub id: String,            // human artifact id from frontmatter `id` (resolution key)
    pub uuid: Option<Uuid>,    // durable catalog id from frontmatter `uuid` (UUID7); None if absent
    pub doc: QuireDocument,
}

pub struct RepoLoad {
    pub documents: Vec<LoadedDocument>,
    pub diagnostics: Vec<Diagnostic>,   // per-file parse failures, skipped paths
}

impl RepoLoad {
    pub fn load_repo(root: &Path) -> RepoLoad;
    pub fn load_repo_with(root: &Path, opts: WalkOptions) -> RepoLoad;
}
```

### Walk semantics

- The walk SHALL be **ignore-file aware**: `.gitignore` and `.ignore` entries under the root are honored by default (via the `ignore` crate), so vendored/build directories are skipped. `WalkOptions` MAY disable this. As in git, an ignore rule does not apply to a file that git tracks: where the root lies in a git work tree, a tracked file with a document extension SHALL be read although a rule matches it.
- Only files matching the markdown extension set (`.md` by default, in any letter case; configurable via `WalkOptions`) are parsed. Non-markdown files are skipped silently.
- Corpus membership SHALL be **type-driven, not filename-driven**: a markdown file carrying a frontmatter block is a candidate document whatever it is named, and a markdown file with **no frontmatter block is not a document**. There is no skip set and no `WalkOptions::skip_names` (CR-044). A non-document under the walked root SHALL emit a non-fatal `Diagnostic::DocumentWithoutFrontmatter` naming its path — warning tier, exit code unchanged, the file still contributes nothing — with two cases distinguished. The block is *malformed* when its author wrote one and it cannot be read: a complete `---` fence pair whose content is not a YAML mapping, or a `---` line that is not closed, does not begin on the first line, or has a space after the dashes. Such a line opens a block when a `key:` line follows it directly, or when an `id:`, `type:`, `object:` or `relationships:` line follows it after blank lines and YAML comments. A block that lost its opening line is malformed too: the file begins with one of those four keys, and a `---` line closes the block. Every other file has *no* block. It SHALL NOT be re-suppressed by filename: a name list is exactly what CR-044 removed (CR-048).
- The walk SHALL be bounded by the **document root** the caller supplies: it never ascends above that root and never reads a document outside it; ignore files above the root and the git index of its work tree decide only which files below it count. The document root is the directory that holds authored documents — by ecosystem convention `<repo>/spec` — and is **not the repository root**; consumers derive it from their scope rather than passing the scope through ([FR-050](./FR-050-declarative-coverage-computation.md) states the two-root derivation). A caller whose document root is missing surfaces that as a named condition; falling back to walking a wider tree is how a repository-wide crawl survives unnoticed (CR-045).
- Frontmatter present but naming an unregistered `type` is still a corpus document. Which types are acceptable is a validation question ([FR-025](./FR-025-spec-corpus-model.md), bundle postures), not the walk's.
- Hidden files/directories (dotfiles) are skipped by default; configurable.
- Symlink loops SHALL be broken via a visited-canonical-path set (same guarantee as [FR-013](./FR-013-archetype-loader.md)); a cycle emits a warning diagnostic and the branch is skipped.

### Unread documents

The walk is tolerant, so a result computed over its corpus can be smaller than
the corpus on disk. That difference is a fact of the result and SHALL be carried
in it. An **unread document** is a file or directory with a `path` relative to
the root that the result is computed over (the repository root; the scope root of a
coverage run), a `reason` and a `message`:

| `reason` | What was not read |
|---|---|
| `unreadable` | A file under a document name that is not UTF-8 text (a NUL character in a file without a frontmatter block included), cannot be opened, or is not a regular file; a document that git tracks and a sparse checkout leaves out of the work tree; an ignore file that cannot be read or has a line that is not a pattern, which can hide a document |
| `unreadable-directory` | The document root, or a directory below it, that cannot be listed; the document root when the git index of its work tree cannot be read, because the tracked files are then unknown, a `.git` file that names a missing git directory included; an ignored directory that holds a tracked document and cannot be entered; a directory that a sparse checkout leaves out as a whole; a submodule below the root that is not checked out |
| `malformed-frontmatter` | A file whose frontmatter block is malformed as defined above |
| `no-frontmatter` | A file without a block that states an artifact id which no document of the corpus has |
| `unknown-type` | A loaded document that no declaration can select, because its `type` is not the exact name of a loaded archetype although the document belongs to one |
| `criteria-not-read` | A loaded requirement document whose acceptance criteria were not read, in the cases [FR-050](./FR-050-declarative-coverage-computation.md)-AC-89 states (PLAT-3274) |

- The walk follows no symbolic link and reads nothing outside the document
  root. A link under a document name, or to a directory, SHALL be an unread
  document unless the walk reads the target under its own name. A link to
  nothing is one when it has a document name or no extension.
- A file without a frontmatter block **states an id** when its name begins with
  the id, when its first heading begins with it, when a line `id: <id>` outside a
  code block states it, or when a table row defines it:
  the first cell is the id of an element (`FR-002-AC-1`), or is an id in a row
  that names such an element in another cell. The id counts when no loaded
  document has it as its own id, and when its kind (`FR`) is one that an archetype's `id_pattern` or a loaded document
  uses. Where no document was loaded and no `id_pattern` names a kind,
  every id whose kind ends in a capital letter counts. Where documents were loaded and none has a numbered id,
  and no `id_pattern` names a kind, the same ids count except the name of a standard: an id of the kind
  `IEC`, `IEEE`, `ISO`, `ISO-IEC` or `RFC`. An id that the file states in a table row does not count either when a
  loaded document has it in the first cell of a row; an overview that lists
  `FR-002` does not stand in for a file whose name or heading states it. A file
  that states no such id is not a document and not unread: a README, an index of loaded documents, a note.
- A document belongs to an archetype when its `type` differs from the
  archetype's name only in letter case, or its `id` is of the kind that the
  archetype's `id_pattern` produces. A document of a type that no module knows,
  under an id of no known kind, is not unread.
- An ignored entry that git does not track, a hidden entry, a file with another extension (but see AC-23), and a path that the
  traceability model's `exclude` matches are outside the corpus and not unread. A directory is outside it too
  when the globs match everything below it: `spec/vendor/**` does not match the name `spec/vendor`.
- A tracked document that is missing from the work tree is not unread when the
  git index does not mark it as left out by a sparse checkout: its author removed it.
- A result over a corpus of several members names each member's repository in
  `repo`.
- A source file or directory that the symbol extraction could not read
  ([FR-051](./FR-051-source-symbol-extraction.md), AC-81) has the same record, in a
  list `unread_sources` of its own, with the reasons `unreadable`,
  `unreadable-directory`, `unparseable` and `source-kind-not-read`.
- Whether an incomplete result passes is decided once, here: a report that
  carries these lists does not. Each such report SHALL offer one check that fails
  when one is not empty, so a strict consumer does not have to know the reasons.
  Bundle validation (`validate_bundle`) is excepted: it judges the documents it
  was given, carries neither list, and names each unread file and directory as a
  finding (AC-16, and for an absent or unknown `type` the findings of FR-038), so
  none is passed over in silence.
  The verdict on completeness is that of a report computed over the corpus.

### Parallelism

- File parsing SHALL run on a **rayon** parallel iterator over the discovered file list, so the CPU-bound parse scales with available cores ([NFR-015](../non-functional/NFR-015-repo-walk-throughput.md)).
- The directory walk itself MAY be sequential (it is I/O-bound and cheap relative to parsing); the parse fan-out is where parallelism applies.
- `load_repo` SHALL be deterministic in its **output ordering**: `documents` is sorted by path so the result is reproducible regardless of thread scheduling ([NFR-006](../non-functional/NFR-006-determinism.md)).
- **No shared mutable state.** The parallel parse SHALL be *data-parallel*: each task parses one file into an owned result with no mutation of shared state; results are collected (e.g. `par_iter().map(...).collect()`), not pushed into a shared mutable buffer. This is the invariant that keeps the engine free of hand-written synchronization (no `Mutex`/`RwLock`/atomics in first-party code) — verified by FR-024-AC-9 and a `Send + Sync`-bound audit, not merely assumed.

### Failure model

- A file that fails to parse SHALL NOT abort the call. The failure is recorded as a `Diagnostic` (path + reason) and the remaining files load. `RepoLoad.documents` contains the successes; `RepoLoad.diagnostics` contains the failures and skips ([US-011-AC-2](../usecase/US-011-python-parses-repo-via-bindings.md)).
- A `root` that does not exist or is not a directory returns an empty `RepoLoad` with a single warning diagnostic — not a panic, not an `Err`.

### Identity (read, never derived) — CR-002

`quire-rs` reads identity from frontmatter; it does NOT derive ids from path or content, and it does NOT write ids back into files during a load. Going forward, quire authors a durable `uuid` into every document's frontmatter (see new-doc creation, [FR-001](./FR-001-render-dispatch.md) / §8), so the loader simply reads it.

- `LoadedDocument.id` — the **human artifact id** from frontmatter `id` (e.g. [FR-023](./FR-023-python-binding-surface.md)). This is the intra-spec resolution key ([FR-026](./FR-026-intra-spec-reference-resolution.md)/027): `ix://` link targets and `relationships` reference it. If frontmatter has no `id`, the document is keyed by its `uuid` string and a `Diagnostic::UntypedArtifact` is emitted.
- `LoadedDocument.uuid` — the **durable catalog id** from frontmatter `uuid`, a UUID7 (time-ordered, move/rename-stable). Carried for downstream/cross-spec use (the service layer's global identity). A document lacking a `uuid` produces a non-fatal `Diagnostic::MissingUuid` (it is NOT synthesized at load time and the file is NOT mutated).

> **CR-002 note:** This replaces the original FR-024 recipe ("content-derived SHA-256 → UUID5, matching `loader.py` `_content_hash`/`_synthetic_uuid`"), which was factually wrong — the Python loader used a *path-based* `uuid5(custom-ns, "id://"|"path://")`, and path/content-derived ids break on move/edit. The durable-`uuid`-in-frontmatter model (UUID7, authored by quire) was adopted instead. See spec.md §2.2 (ID-generation scope relaxed) and the project decision record.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-024-AC-1 | `load_repo` over a fixture tree with N markdown files returns N `LoadedDocument`s, each with a parsed `QuireDocument` matching a direct `parse_document` of that file. | Test |
| FR-024-AC-2 | A fixture tree containing one malformed file returns the N-1 good documents plus exactly one diagnostic naming the bad file; the call does not error or panic ([US-011-AC-2](../usecase/US-011-python-parses-repo-via-bindings.md)). | Test |
| FR-024-AC-3 | A `.gitignore` entry excluding a subdirectory causes files under it to be skipped by default; with `WalkOptions` disabling ignore-files, they are parsed. | Test |
| FR-024-AC-4 | `documents` is sorted by path; two runs over the same tree produce byte-identical ordering and content ([NFR-006](../non-functional/NFR-006-determinism.md)). | Test |
| FR-024-AC-5 | A symlink loop inside the tree completes with a warning diagnostic and no infinite walk (parity with [FR-013-AC-7](./FR-013-archetype-loader.md)). | Test |
| FR-024-AC-6 | A document's `LoadedDocument.id` equals its frontmatter `id` (empty string when absent), and `LoadedDocument.uuid` equals its frontmatter `uuid` parsed as a `Uuid` (`None` when absent or unparseable); neither is derived from path or content, and no file is written during load. Both are read from the header tier (`parse_header`, [FR-005](./FR-005-parse-document-api.md), CR-046) — the guarantee is unchanged, its source is narrowed to the one frontmatter extraction that also decides membership. A document missing `uuid` emits a non-fatal `Diagnostic::MissingUuid { path }`. (Corpus-level id/type keying diagnostics — duplicate id, untyped — are [FR-025](./FR-025-spec-corpus-model.md)/[FR-027](./FR-027-whole-spec-query-api.md) concerns, not the walk's.) | Test |
| FR-024-AC-7 | A `root` that points to a regular file or a nonexistent path returns an empty `RepoLoad` with one warning diagnostic (no error, no panic). | Test |
| FR-024-AC-8 | A criterion bench measures `load_repo` over a 1,000-document corpus on 1 and 8 threads and records the speedup (feeds [NFR-015](../non-functional/NFR-015-repo-walk-throughput.md)). | Test |
| FR-024-AC-9 | The **parallel parse fan-out** uses no shared-mutable synchronization: it is a `par_iter().map().collect()` of owned results, with diagnostics gathered after the parallel region. Interior mutability elsewhere in `src/corpus` appears **only** as a named, justified exemption in `scripts/audits/check_no_shared_mutable.sh`, whose pattern now also catches `OnceLock`/`OnceCell` so exemptions are visible, not silent (CR-047). | Inspection |
| FR-024-AC-10 | A document root containing a typed `tests.md`, an untyped `tests.md` in a sibling directory (frontmatter, no `type` key), a `notes.md` declaring an unregistered type, a frontmatter-less draft, and a malformed-frontmatter file loads exactly the first three; each frontmatter-less file under the root is absent from `documents` **and emits exactly one non-fatal `DocumentWithoutFrontmatter` warning naming its path**, with the malformed case distinguished. Frontmatter-less files *outside* the walked root (`README.md`, `CHANGELOG.md` at the repository root) are never visited and produce nothing. No filename participates in any decision (CR-048). | Test |
| FR-024-AC-11 | `glossary_terms_from_path` applies the same membership rule as the walk: a frontmatter-less file carrying a `## Terms` or `## Ubiquitous Language` heading contributes no project term, while the same content in a document does. | Test |
| FR-024-AC-22 | (PLAT-2901) A document with a repeated frontmatter key is loaded, and the walk emits one `RepeatedFrontmatterKey` diagnostic with its path, the key and both lines for each repetition. `validate_bundle` reports each repetition once as an error in both postures, also for a document without a known type. | Test |
| FR-024-AC-12 | `validate_bundle` bridges each walk `DocumentWithoutFrontmatter` diagnostic into exactly one `BundleReport` **warning** naming the path — in both postures, never an error and never affecting `is_valid()` — and the two flavors carry distinct machine reasons: `no-frontmatter` for an absent block, `malformed-frontmatter` for a block that is not a YAML mapping (CR-051). | Test |
| FR-024-AC-13 | One file or directory of each of these kinds, added to a readable corpus, gives exactly one unread document with its path and reason: a byte that is not UTF-8, UTF-16 with and without a byte order mark, no read permission on the file or on its directory, a block that is not YAML, a block without its closing fence, also when a comment or a blank line stands before its first key, a block without its opening fence, a block below a blank line, a fence with a trailing space, a link to a file or directory that the walk does not read, a link to nothing, a socket under a document name, and an ignore file with a line that is not a pattern. A file that the model's `exclude` matches gives none, and neither does a closed directory, a link to a directory or a submodule that is not checked out when the globs match everything below it. The glossary walk gives the same diagnostic for each file that is not UTF-8 text. | Test |
| FR-024-AC-14 | A file without a frontmatter block is an unread document exactly when it states an id that no loaded document has, of a kind the corpus uses (one that an archetype's `id_pattern` produces or a loaded document has): by its name, by its first heading, by a line `id: <id>` outside a code block, or by a table row that defines it. A loaded overview that lists the id in a table hides the file only when the file too states it in a row alone. A README, an index that lists loaded documents and their criteria, notes named after a loaded document, and a page named after a standard (`ISO-9001`) are not. Where no document was loaded and no `id_pattern` names a kind, every id whose kind ends in a capital letter counts, that of a page named after a standard included, so a corpus of which no document was read is not taken for empty. Where documents were loaded and none has a numbered id, and no `id_pattern` names a kind, every such id counts too (`FR-002`, `SENSOR-1`), except one of the kind `IEC`, `IEEE`, `ISO`, `ISO-IEC` or `RFC`, which names a standard. | Test |
| FR-024-AC-15 | A loaded document whose `type` differs from an archetype's name only in letter case, or whose `type` is absent or unknown while its id is of the kind that an archetype's `id_pattern` produces, is an unread document with reason `unknown-type`. A document of an unknown type under an id of no known kind is not. | Test |
| FR-024-AC-16 | `validate_bundle` gives one warning of the `bundle` pack for each file or directory that the walk could not read, with the reason of the unread document and in both postures, beside the frontmatter warnings of AC-12. It also gives one `bundle` warning with reason `unknown-type`, in both postures, for each loaded document whose `type` differs from an archetype's name only in letter case; like the other results for a document's type it is not registrable (FR-057-CON-1). A document with an absent or unknown `type` has the findings of FR-038. | Test |
| FR-024-AC-17 | Each report that carries unread documents and unread source files has one check that succeeds when there are none and otherwise fails with an error that names every path. | Test |
| FR-024-AC-18 | In a git work tree, a linked one included, a tracked document that an ignore rule matches, by its own name or through its directory, is loaded, and the coverage, relation and design matrix reports count it as without the rule. An untracked document under the same rule is neither loaded nor unread, and a hidden or template directory stays outside the corpus. The same holds for each version (2 to 4), object format and split form of the git index, a split form with deleted and replaced entries included. An index that cannot be read, and a `.git` file that names a missing git directory, make the document root an unread directory; a git directory without an index tracks nothing. An ignored directory that cannot be entered and holds a tracked document is one unread directory. | Test |
| FR-024-AC-19 | A submodule below the document root that is not checked out is one unread directory. In one that is checked out, nested submodules included, the documents are loaded as in a repository of their own: an ignore rule of the outer repository that matches the submodule does not apply, and a tracked document that a rule of the submodule matches is loaded (AC-18). A document is loaded once, also while a merge conflict lists it more than once in the index. | Test |
| FR-024-AC-20 | A document whose extension is written `.MD` is loaded and counted like one with `.md`. | Test |
| FR-024-AC-23 | (PLAT-3586) A file under the root whose name ends with `.markdown`, `.mdown`, `.mdwn`, `.mkdn` or `.mkd` in any case, and whose frontmatter states an `id` or whose name begins with one such as `FR-002`, is an unread document with its path and a reason that names the id and the endings that are read, also when some of its bytes are no UTF-8. One without an id in either place is neither, and neither is a file with another ending. When the caller's `extensions` hold the ending, the file is loaded. | Test |
| FR-024-AC-21 | Each tracked document that a sparse checkout leaves out of the work tree is an unread document, and a directory that a sparse index lists as a whole is one unread directory. A tracked document that its author removed from the work tree is neither. | Test |

> **PLAT-2550 note (2026-12-22):** The walk named what it could not read in
> `RepoLoad.diagnostics`, and no result looked there. A requirement in a wrong
> encoding, behind a missing permission or with a typo in its frontmatter left
> the counts, and a strict run that had failed on it passed. Walk errors were
> dropped before that point, so an unreadable directory was named nowhere.
> PLAT-2581 is the same defect in the path query. AC-13 to AC-17 state what a
> result says about them. The rule for a file without frontmatter keeps the
> decision of CR-044: no filename takes part in it, only a stated id does. AC-18 to AC-21 close the
> ways in which a tracked document was left out without a word: PLAT-2581 names
> the ignore rule and the extension in capital letters, and a sparse checkout is
> the same case for a file that git left out itself.

> **CR-044 note (2026-08-15):** The original walk semantics above declared a
> default skip set of `{README.md, tests.md}`, "matching
> `filament_parser/loader.py`'s `_DEFAULT_SKIP`". Both the rule and its
> justification are withdrawn.
>
> **The constant meant something else upstream.** In `loader.py` it was a
> **graph-ingestion** filter. `filament-parser-lib` states it
> outright: the listed files "validate via quire as their own archetypes but
> are **not graph nodes**." an earlier quire-rs commit copied the list into
> `load_repo` — a *validation* loader — and *"not a graph node"* silently became
> *"not a document."*
>
> Two independent confirmations it was a slip, not a decision. The Python list
> carried four names and the Rust one took two, because `index.md`/`log.md` had
> already been promoted to real archetypes — the same correction, already made
> twice. And the premise expired: `tests.md` was a frontmatter-less checklist
> when this was written, whereas `spec-artifacts-process` now ships a
> `TestMatrix` archetype with a frontmatter schema, an `id_pattern` and a
> `body_extraction` contract, and this repo's own `spec/tests.md` opens
> `id: TM-001 / type: TestMatrix`.
>
> **The cost was structural, not cosmetic.** The engine could not load the
> canonical instance of a document type its own module registers. Downstream,
> `spec-artifacts-process` was forced into path binding — three near-identical
> `document:` targets, one per filename the ecosystem happens to invent — and
> `tests/it/spec_dogfood.rs` hand-rolled a `read_dir` recursion precisely so
> TC-794 could reach `spec/tests.md`. That was the type-driven rule, already
> implemented, in a test, as a workaround for the engine not implementing it.
>
> **The replacement rule is frontmatter presence**, which is what actually
> retires `README.md` and generalizes to every stray `.md` — a CHANGELOG, an
> AGENTS file, a design note — without the engine knowing any of their names.
> It has to be stated explicitly because `validate_document` *errors* on a
> document missing `type`, which is the reason `README.md` needed a name-based
> skip in the first place.
>
> **Blast radius. [RAN]** `scripts/classify_matrices.py` over the ecosystem
> corpus, worktrees and `-task<N>` copies deduped: no matrix at a bound path
> lacks a frontmatter block, most are typed `TestMatrix` and stay, and the
> mis-typed ones include documents declaring `type: index`, which is those
> documents saying they are not matrices. Real matrices become visible for the
> first time, in filename conventions the enumeration never covered — `spec/test-matrix.md`,
> `spec/test_matrix.md`, `spec/traceability_matrix.md`, `spec/*/matrix/tests.md`.
>
> **Many matrices fail the current contract once visible.** That is the deliverable, not a cost. No suppression is added to
> keep validation green.

> **CR-045 note (2026-08-15):** The walk-bounding clause under *Walk semantics*
> is new. Nothing anywhere declared a document root — `quire coverage`, `fix`,
> and OKF `validate` all handed the repository root to `Spec::from_path`, so
> "every document" meant every `.md` in the repository: `README.md`,
> `AGENTS.md`, `CHANGELOG.md`, `plan/`, `reviews/` and `docs/` were read and
> fully parsed as candidate spec documents. That misrouted traversal produced
> 9,172 `required 'type' is missing` errors across 223 repos, which CR-044
> then silenced at the membership layer — the right membership rule, but also
> the evidence of this bug being discarded. The bound is stated here because
> the walk is where it must hold; the two-root derivation consumers use to
> honor it lives in [FR-050](./FR-050-declarative-coverage-computation.md)
> (agent-ix/quire-rs#91, umbrella #90).

> **CR-046 note (2026-08-15):** AC-6's identity read is narrowed to the
> header tier: `walk::parse_one` calls `parse_header`
> ([FR-005](./FR-005-parse-document-api.md)), which decides membership and
> identity in **one** frontmatter extraction — retiring the walk's own
> `read_identity` and the duplicate `is_document` extraction CR-044 had
> introduced after the full parse. The guarantee (read, never derived; no
> file written) is unchanged (agent-ix/quire-rs#92, umbrella #90).

> **CR-047 note (2026-08-15):** AC-9 is **narrowed to the walk and stated
> that way** — from "no `Mutex`/`RwLock`/`Atomic*` anywhere in first-party
> `src/`" to "the parallel parse fan-out uses no shared-mutable
> synchronization" (agent-ix/quire-rs#93, umbrella #90). The occasion is the
> FR-025 lazy body tier: a per-document once-init cell behind `Arc<SpecInner>`
> is a different mechanism with a different failure surface than the walk —
> the rayon fan-out builds every document with an empty cell and parses no
> body, so the data-parallel-collect invariant this AC protects is untouched.
> The audit is **not loosened until it goes quiet**: its pattern is *widened*
> to also match `OnceLock`/`OnceCell` (which the old pattern missed entirely —
> `declared_tables.rs` had carried compile-once `OnceLock` regexes invisibly),
> and every hit must either fail the build or appear in a **named exemption
> list** (`file|match-substring|why`) stating what is exempt and why. The
> concurrency risk the blanket ban stood in for moves to explicit coverage:
> the [NFR-018](../non-functional/NFR-018-ffi-sanitizer-lanes.md) TSAN lane
> (TC-816).

> **CR-048 note (2026-08-15):** CR-044's *silent* drop is inverted — the
> membership rule stands, the silence does not. The silence was justified
> entirely by tolerating a walk pointed at a repository root, where
> `README.md`, `AGENTS.md`, `CHANGELOG.md` and `plan/*.md` are legitimately
> present and legitimately not documents; silence was the only way to stop
> 9,172 false errors across 223 repos. CR-045 expired that rationale: with
> the walk bounded to the document root, those files are never visited, and
> what remains is a markdown file someone put in the spec directory with no
> front block — almost certainly an authoring mistake (a draft missing its
> front block, a malformed `---` fence, a note filed in the wrong place).
> Dropping it in silence was the noisy-warning problem running the other
> way: **a real error nobody ever saw** — absent from the corpus, from
> `index.md` completeness, and from coverage denominators, with nothing
> saying so. The warning is **never re-suppressed by filename**: deleting
> `DEFAULT_SKIP` is why `TestMatrix` is loadable at all, and a new name list
> to quiet this finding would undo it. `FrontmatterStatus` already
> distinguishes a malformed block (complete fences, not a YAML mapping) from
> an absent one, so that sharper case carries its own message; the no-fence
> and unterminated-fence cases both classify `Absent` (FR-006, CR-011) and
> share one. AC-10's "produce no diagnostic" assertion inverts; TC-807's
> `README.md`/`CHANGELOG.md` fixtures move outside the document root, where
> CR-045 makes them invisible rather than tolerated. `validate_bundle`
> bridges the walk diagnostic into `BundleReport` as a warning (reason
> `no-frontmatter`) in both postures, so `quire validate` actually shows it
> (agent-ix/quire-rs#95, umbrella #90).

## Dependencies

- **Upstream**: [StR-005](../stakeholder/StR-005-native-python-bindings.md), [FR-005](./FR-005-parse-document-api.md), [FR-025](./FR-025-spec-corpus-model.md)
- **Downstream**: [FR-025](./FR-025-spec-corpus-model.md), [FR-026](./FR-026-intra-spec-reference-resolution.md), [FR-027](./FR-027-whole-spec-query-api.md)
