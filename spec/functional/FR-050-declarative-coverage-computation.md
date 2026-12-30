---
id: FR-050
title: "Declarative Coverage Computation"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/spec/usecase/US-017"
    type: "implements"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-051"
    type: "requires"
    cardinality: "1:1"
  - target: "ix://agent-ix/quire-rs/spec/functional/FR-027"
    type: "requires"
    cardinality: "1:1"
---
# FR-050: Declarative Coverage Computation

## Description

`quire-rs` SHALL compute a deterministic requirement-coverage rollup — the
FR→AC→TC→test reconciliation the `gap-analysis` workflow currently performs by
grepping — and `quire-cli` SHALL expose it as `quire coverage`.

The engine SHALL NOT hardcode FR/AC/TC semantics. Coverage is driven by a
**declarative traceability model** that a Filament module declares in its
`manifest.yaml` under a `traceability:` section — the same
spec-semantics-as-module-data pattern as `body_extraction`, `lint_rules`, and
`grammar_ref`. The model SHALL declare:

- **Trace targets** — which archetype + section + source mints trace ids. A
  target source is selected with `from: table_row | list_item | heading`.
  `table_row` reads the declared `id_column` from tables in the selected
  section; omitting `from` retains this existing table-row behavior. `list_item`
  reads list items in the selected section, and `heading` reads headings in the
  selected section. The latter two sources use a declared pattern whose first
  capture group supplies the trace id. Targets include those minted by an
  auxiliary trace source outside the corpus walk (e.g. Test Matrix rows in
  `spec/tests.md`). A target MAY set
  `required: false` when its archetype or section is optional. A corpus with no
  document of that archetype, or a selected document without the section,
  emits no missing-target finding; a present section is still scanned and
  validated. Omission means `required: true`.
- **Document references** — which columns or annotations reference which
  target kinds (e.g. the `Verification` cell annotation `Test (TC-nnn)` → TC
  targets; the matrix `Traces To` column → requirement/AC targets). These
  declarations also drive [FR-049](./FR-049-verification-reference-integrity.md).
  A declaration MAY additionally request two normalizations of the cell before
  ids are extracted, both off by default (CR-015): `expand_ranges` turns a
  same-prefix range (`FR-001..FR-006`) into its concrete ids, and
  `strip_annotations` drops parenthetical spans so a qualifier
  (`FR-022-AC-5 (superseded by FR-030)`) contributes one reference, not two.
  A declaration MAY also declare `kind_column` and `kind_targets`, which type
  a reference by a sibling column; they affect only
  [FR-049](./FR-049-verification-reference-integrity.md) validation (coverage
  computation ignores them), and a declaration omitting both serializes
  identically to before (the `status_column` precedent, FR-050-AC-45).
- **Status vocabulary** — the matrix status column and which values class as
  `complete`, `pending`, `failed`, or `retired`. A cell SHALL class by its
  **leading marker**, so an authored qualifier (`✅ Complete`,
  `⚠️ scale evidence deferred`) classes correctly while keeping the note that
  carries why (CR-015).
- **Column vocabularies** — a `vocabularies:` block declaring the values a
  matrix column admits (first entry: `test_type`). The engine SHALL treat these
  as the single source for both validation and the rollup, so a module's
  contract and its coverage computation cannot disagree about what a column
  means (CR-015).
- **Trace-tag grammar** — a reference to the source-tag patterns
  ([FR-051](./FR-051-source-symbol-extraction.md)) that bind source symbols to
  trace ids.

Given a loaded `Spec` corpus, a `Registry` with a declared model, and a symbol
graph from [FR-051](./FR-051-source-symbol-extraction.md), the engine SHALL
reconcile declared targets, declared references, and scanned source tags
generically, and SHALL emit a machine-readable report containing:

1. **Unbacked rows** — live declared reference rows (e.g. matrix test cases) whose
   trace target has no backing `verifies` relation from any source symbol;
   explicitly retired declarations remain visible separately.
2. **Status lies** — rows whose status classes as `complete` while their
   target has no backing source symbol.
3. **Untracked symbols** — source symbols carrying a trace tag that resolves
   to no declared target, reference row, or derived obligation (CR-187, R2:
   an obligation's own id counts as declared).
4. **Per-target-group counts** — for each minting document (e.g. each FR),
   backed and total trace-target counts.
5. **A computed coverage matrix** (`coverage_matrix`, CR-187) — the module's
   derived obligations (FR-053), grouped by their stating document into
   `requirements[].criteria[]`, each criterion carrying its binding test
   symbols, a computed static status, and any diagnostic-only claims that
   explain why a source occurrence naming it does not provide backing. Unlike
   1-4, its population is the **obligation set**, not the trace-target set: a
   minted trace target with no corresponding obligation (a bare `test-case` or
   `suite` row) is not a
   requirement and contributes no entry.

### Retired declaration rows (PLAT-1236)

An explicitly retired declaration is historical identity, not live behavior
awaiting verification. The model MAY declare `traceability.vocabularies.retired`
as a list of nonblank verification-cell values. The engine SHALL match only the
whole declared value after the reference declaration's annotation normalization
and surrounding whitespace removal, never a substring in the statement or an
undeclared lifecycle word. Omission means no additional retired values. A value
MUST NOT also be declared in `no_source_symbol`: retirement removes a live
obligation; a non-symbol verification method does not.

A document-reference row SHALL be retired when either its selected authored
status classes as `retired` under the existing status vocabulary or its own
reference/verification cell matches that declared retirement vocabulary. This
classification SHALL apply before unbacked-row or status-lie classification,
regardless of source backing. A retirement SHALL identify its own document,
row locus and own row id; it SHALL NOT retire another document's row merely
because the same id or a referenced id appears there. A minted row at that same
locus SHALL keep its declared identity and actual `backed` fact, with
`retired: true`; a source tag SHALL NOT be manufactured.

A row of a non-combinatorial obligation source SHALL also be retired when the
head of its declared method cell (any trailing parenthetical dropped) matches
the retirement vocabulary, whether or not a reference declaration reads its
table (FR-050-AC-75). This covers constraint and metric rows. Such a retirement
is recorded under the obligation source's name; a metric row, which mints no
trace target, has no own row id there and enters no group count.

The report SHALL retain each retired declaration in `retired_rows`, naming the
reference declaration or obligation source, document, own row id when present, target ids, 1-based
line, deciding column and authored value, and all authored cells as untruncated parsed values. The
cells preserve the statement and withdrawal reason even when no obligation
source selects the row. Records SHALL be ordered by reference, document, row
id and line and deduplicated only for the same declaration and row identity.
A retired criterion SHALL remain in `obligations` and `coverage_matrix` with its
statement, method and actual binders; its computed matrix status SHALL be
`retired`, never `tagged` merely because it is no longer live.

`groups` and `totals` SHALL count live targets in `total` and actual live backing
in `backed`, and SHALL separately count retired minted targets in `retired`.
`minted_targets` SHALL retain both populations, so its length equals
`totals.total + totals.retired`; its live backed records equal `totals.backed`.
The additive `retired` keys and `retired_rows` SHALL be omitted when empty,
preserving reports for models with no retired declarations. A declared
retirement value is not a verification method and SHALL NOT produce an
`uncatalogued-verification-method` warning.

Retired rows SHALL contribute neither `unbacked_rows` nor `status_lies` and
SHALL NOT alone make `--strict` fail. A nonempty all-retired minted population
SHALL satisfy the nonempty-population premise, while a genuinely empty
population SHALL continue to fail strict evaluation. The quire-cli consumer SHALL test the combined live and retired minted
population for this premise; inspecting only the live `total` cannot implement
the all-retired case. Other strict failures, including incomplete explicit
evidence inventories, SHALL remain failures.
Live, planned, unknown and misspelled retirement values SHALL retain their
existing unbacked/status-diagnostic behavior. In particular a live Complete
row without evidence SHALL remain a status lie next to a retired row.

### Strict exemption of planned, blocked and parked rows (PLAT-1386)

A spec MAY keep rows for work that is deliberately not yet verifiable
(a parked feature set). Such a row declares that in a status cell. An unbacked
row is **strict-exempt** when its status text is **planned**, **blocked** or
**parked**, as follows.

**Own status.** A row that has a status cell the coverage computation reads
(the reference's `status_column`, or the global `traceability.status.column`)
takes its status from that cell. A status text matches when, ignoring case,
surrounding whitespace and any leading characters that are not ASCII letters or
digits (for example `🚧`), it begins with `planned`, `blocked` or `parked`
followed by the end of the text or a character that is not an ASCII letter or
digit. A trailing qualifier (`🚧 Planned`, `Blocked: awaiting PLAT-9`, `plannedé`) matches, because a non-ASCII
character is not a letter or digit for this rule; `plannedly`, `unplanned` and
an empty cell do not. The three words
are fixed by the engine; no manifest key, module change or severity override is
involved. The match never consults the status vocabulary's classes, so it
applies identically whether the vocabulary classes the value as `pending` or
leaves it undeclared.

**Declared status.** A reference row with no status cell of its own is exempt
when it is unbacked and every reference row that has its own status cell and
whose `target_ids` contain this row's id has an exempt status. When no such row
exists, or any such row is not exempt, the row is not exempt. "Reference" means only
the record's own computed `target_ids` field. Range expansion into `target_ids`
happens only when the declaration opts into `expand_ranges` (FR-050-AC-12); an
unexpanded range contributes only the ids the declaration's pattern itself
captures from it (for example the range's endpoint), nothing is expanded, so a
row the range would have spanned but the pattern does not capture has no
referencing row and is not exempt by this rule. A status cell that is present
but blank is a status cell that does not match: such a row is not exempt and
blocks the exemption of every row that it references. Referencing rows count
whether they are backed, retired or unbacked. The
engine hardcodes no archetype, section or id-prefix semantics for this rule.

An exempt row SHALL remain in the spec, in the coverage census and in
`unbacked_rows`, with its identity, locus and target unchanged. Each exempt
`unbacked_rows` record carries `strict_exempt: true`, a field omitted on every
other record, and the report carries the number of exempt rows as
`totals.strict_exempt_unbacked`, a count separate from every other total and
serialized only when nonzero (a report with no exempt rows is byte-identical to
one produced before this rule). Both are optional additive keys of the
published output schema `schemas/output/coverage-v1.schema.json`, as `retired`
is: `totals.strict_exempt_unbacked` an integer with `minimum: 1`, and the
record's `strict_exempt` a boolean with `const: true`. The schema file is
amended by the implementing change, not by this specification change.

**Verdict.** Exempt rows are excluded from the unbacked-row count that decides
the strict verdict and from the count that an `error`-promoted
`coverage:unbacked-row` check ([FR-048](./FR-048-per-check-grammar-severity.md))
tests; they still appear in `unbacked_rows` and in the separate count. A
strict run SHALL exit 1 when at least one non-exempt unbacked row exists
(including every row with any other status, a blank status, and a criterion
with no exempt referencing row), and SHALL exit 0 when the only unbacked
rows are exempt and no other strict premise fails, including when
`coverage:unbacked-row` is promoted to `error`. The exemption covers only the
unbacked-row premise: status lies, the empty-population premise, incomplete
explicit evidence inventories and every other strict failure are unchanged. A
`--severity coverage:unbacked-row=off` override remains global and is neither
required nor consulted.

**Surfaces.** This crate computes the exemption and the two report keys. The
exit code and the text line `strict-exempt unbacked rows (planned/blocked/parked): N`
(printed on its own line when N is nonzero) belong to `quire coverage` in
`agent-ix/quire-cli`, whose FR-017-AC-7 (`--strict` exits 1 when a row is
unbacked) and its error-promotion count SHALL be amended in step to exclude
exempt rows; that amendment is required companion work, outside this
repository.

### Explicit retained-evidence mode (PLAT-1160 / FR-078)

[FR-078](./FR-078-qualified-evidence-binding.md) extends this source-only
contract through the opt-in Rust `coverage::compute_with_evidence` boundary.
Accepted qualified records feed the existing reconciliation as explicit exact
backing; they do not become fictitious source `verifies` relations. Own-ID
backing rules remain unchanged. On this path only, criterion population and
origin-aware identities come from the supplied owner-issued selected inventory;
a non-Complete inventory retains partial rows and rejects strict completion.
The legacy `coverage::compute` path, its population/serialization and strict
premises remain unchanged when evidence mode is not requested.

On the opted-in path, strict evaluation also retains FR-078's per-act typed
reasons: failed, errored, skipped, stale, wrong revision/selection,
absent, unevaluated, rejected qualification, invalid/ambiguous
target, conflicting record and inventory-incomplete all reject with the
corresponding machine-readable reason (process exit 1 in the acceptance host).
All causes remain visible, including when source backing exists. Zero targets,
non-exempt unbacked rows, contradicted statuses and unread declared inputs
retain their existing strict rejection behavior. The strict exemption above
applies identically on this path: an exempt unbacked row is excluded from the
unbacked-row verdict here as on the legacy path, while a per-act reason (for
example `absent` or `unevaluated`) recorded against a criterion still rejects
as FR-078 specifies. A `waived` result also rejects by default; a host that
passes `WaiverPolicy::Accept` leaves out of the verdict only the `waived`
causes and the unbacked rows at their exact targets, which the report marks
`waived`. An unadmitted waiver is unevaluated, not a waiver or a pass. This is an explicit
conditional extension to the earlier strict premise, not a reclassification of
an already completed report. This spec does not claim a CLI retained-input flag
already exists.

### Unread documents and source files (PLAT-2550)

A document that was not read cannot be counted, so the counts of a report that
misses one say nothing about the corpus. The report SHALL name every such
document, and a strict evaluation SHALL fail on it. The same holds for a source
file that was not read: its tests and markers are missing from the report. This is not verdict policy
in the sense of FR-050-CON-1: the engine states that the measurement is
incomplete, not whether a complete one is good enough. A document that was read
and holds no criteria section is not unread; the existing diagnostics name it
and do not fail a strict run.

### Declared ids (PLAT-2726)

An id is **declared** when the corpus states it as its own: a declared trace target
mints it, whatever the target's `evidence` posture, a row of a declared document
reference has it as its row id, or it is the id of a derived obligation. An id that a
reference cell only cites is not declared by the citation, and a citation that resolves
to nothing is reported by [FR-049](./FR-049-verification-reference-integrity.md).

A test may carry any declared id, whether or not it is a criterion's: a test case row
and a validation criterion row are backed by their own ids. The coverage computation
SHALL give the set of declared ids to a library consumer, so that a consumer that reads
trace ids from another place than the source, such as a test result, tells a declared id
from one that names nothing by the same set.

### Two roots, one scope (CR-045)

`quire coverage --scope <DIR>` SHALL derive **two distinct roots** from its
single scope and never interchange them:

- **document root** — `<scope>/spec`, the only tree walked for corpus
  documents (`Spec::from_path`); the walk never leaves it ([FR-024](./FR-024-parallel-repo-walk.md)).
- **code root** — `<scope>`, the tree scanned for source symbols
  ([FR-051](./FR-051-source-symbol-extraction.md)), **excluding the document
  root** — documents are not source.

A scope with no `spec/` directory SHALL exit with a diagnostic naming the
missing document root — never a silent fallback to walking the scope itself,
which is how the repository-wide crawl survived. `spec/` is convention, not
configuration: no manifest key and no flag relocates it. Report paths remain
relative to `<scope>`, so minted `document:` paths keep their `spec/` prefix
and reports over a compliant repo are byte-identical across the split.

### Declaration-driven body selection (CR-049)

The `traceability:` model is a projection stated before the walk begins —
*these archetypes, these sections, these columns*. The engine SHALL honor it
as a **bound on what is parsed**, not just a filter on what is reported:
during coverage computation, a corpus document whose archetype no trace
target, document reference, or grammar binding names has its body left
unmaterialised ([FR-025](./FR-025-spec-corpus-model.md) lazy tier). Selection
is decided on the header tier (frontmatter `type`), **never by filename**
(CR-044), and `exclude:` globs apply *after* archetype selection, not
instead of it. A selected document lacking a required target section is a
minting finding; one lacking a target explicitly declared `required: false` is
healthy and simply mints nothing. A caller that
needs every body — `quire validate`'s structural pass — asks for every
body; the point is that it *asks*.

`quire coverage [PATHS] --scope <DIR>` SHALL print the
report as JSON on stdout; repeated runs over identical inputs SHALL emit
byte-identical output (NFR-006 ordering discipline). When the active modules
declare no traceability model, the command SHALL exit with a distinct
diagnostic instead of an empty report.

A module other than `spec-artifacts-iso` obtains coverage by declaring its own
model; the engine knows nothing of "AC" or "TC" as concepts.

The coverage report is an input to the ecosystem partition specified by
[FR-066](./FR-066-gap-disposition-census.md). That census deliberately uses
authored rows rather than `totals.total` as its denominator, so a declaration
that failed to mint cannot erase its own gap from the population.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-050-CON-1 | Verdict policy (PASS/CONDITIONAL/FAIL), review gating, and SpecReview authoring SHALL remain outside quire — the `gap-analysis` workflow consumes the report and owns judgment. | Architecture | Inspection |
| FR-050-CON-2 | The coverage computation SHALL perform no network or service I/O; inputs are the corpus, the registry, and local source trees. | Architecture | Test |

## Acceptance Criteria

> **CR-PLAT-2059 (2026-11-29):** Retirement was read only from reference
> rows, and the declared references read acceptance-criteria tables alone, so a
> `-CON-` or `-M-` row with method `Withdrawn` stayed a live untagged
> obligation. This is a rule defect. AC-75 retires such a row from its own
> method cell.

> **CR-PLAT-1236 (2026-11-02):** IR-1141 retained withdrawn criterion
> identities and reasons after deleting the behavior. Coverage read their
> `Verification: Withdrawn` cells as unknown methods and treated the historical
> declarations as missing live evidence. This is a rule defect, not permission
> to tag deleted behavior or downgrade a live claim. The amendment distinguishes
> explicitly module-declared retirement from non-symbol verification and keeps
> both the historical population and the live denominator visible. It also
> applies the already declared `retired` status class consistently. The new
> criteria are planned until PLAT-1236's implementation lands; none claims
> execution credit from this spec-only change.

> **CR-209 note (2026-11-08, PLAT-1170):** the legacy `/// Implements:` doc-comment line still binds, and 16 real uses exist across the ecosystem, so it is not removed. It now says so: a coverage warning per use names the canonical attribute (AC-62), but only when the loaded module declares that attribute form, so a module that has not adopted it is not told to write something it cannot read.

> **CR-203 (2026-11-08, PLAT-316):** ISO IT scenarios are list items and US
> acceptance examples are headings, so a table-only trace target could not
> mint them and their tags stayed untracked. A target now selects its source
> with `from` (FR-050-AC-60). Table targets are unchanged.

> **CR-409 (2026-09-06, agent-ix/quire-rs#409):** the process module's owning
> schema requires `Coverage Status` for functional coverage while its global
> selector is `Status`. This is missing declaration expressiveness, not a false
> #341 diagnostic. A reference may explicitly select a different column using
> the same global value vocabulary. No authored-header migration, guessing,
> status alias, severity relaxation, or verdict change is authorized here.

> **CR-PLAT-161 (2026-12-20):** Per-reference column selection shipped in
> Quire #410, and Process retired the manual Functional Requirement Coverage
> table. An empty `status_lies` list can still accompany a skipped assessment.
> AC-76 projects the existing status-column diagnostic into structured output.
> Process permits a Test Case Summary without a Status column. A table with no
> status axis stays outside the assessment. Computed coverage and diagnostics
> are unchanged.

> **CR-187 (2026-09-27, PLAT-1077, revised across two SR-117/SR-118 fix
> rounds):** the hand-maintained Test Matrix (`spec/matrix.md` /
> `spec/tests.md`) mixes mechanical FR→AC→TC bookkeeping with a hand-set
> Status column, and the two drift. AC-47..51 add a second, **computed**
> rollup, alongside the existing reconciliation rather than replacing it.
> **This is not entirely additive**, and the two ways it is not are stated
> once here rather than left for a reader to infer from AC-50 alone
> (SR-117 round-2 FND-010): an obligation-only id (R2, below) leaves
> `untracked_symbols`, and a range written in any tag form (R4, FR-050-AC-50)
> no longer binds an id it used to — so `totals`, `unbacked_rows` and
> `backed` can change for a corpus that has either shape. `status_lies` and
> `no_symbol_rows` are unaffected by both.
>
> **The population is the derived obligation set, and nothing else (R1).**
> The first draft of this note defined it as every non-`reference-only`
> minted trace target, which quietly re-admits the Test Matrix: the ISO
> module declares `test-case` (archetype `TestMatrix`), `suite` and
> `inspection` as ordinary source targets, so `spec/tests.md` would mint a
> `requirements[]` entry holding every TC row (SR-117 FND-001). A minted
> trace target is not a criterion by itself — `test-case`, `suite` and
> `inspection` never become one. Only a module's declared `obligations:`
> sources ([FR-053](./FR-053-obligation-record.md)) decide what counts, so
> the module keeps deciding, not the engine.
>
> **A tag binds to an obligation when it names the obligation's own id
> (R2).** An id minted *only* as an obligation — for example an NFR metric
> rendered from a module's declared `id_format` (`{document}-M-{row}`,
> [FR-053](./FR-053-obligation-record.md)), or a combinatorial source's
> rendered id ([FR-061](./FR-061-combinatorial-obligations.md)), whatever
> shape the module's own `id_format` declares — has no corresponding trace
> target, so a `#[trace("NFR-012-M-1")]` tag used to resolve to nothing
> declared and land in `untracked_symbols` (SR-117 FND-002). **This changes
> existing behavior:** an obligation's own id now joins the population a
> `verifies` relation resolves against, the same way a minted trace target's
> id already does, so such a tag is no longer reported as untracked (nor in
> `unmatched_tags`, which is a different, unbound-token channel). A tag
> naming a TC id via `target_ids` is not part of the matrix's status — TC
> ids are being retired.
>
> **Ignored forms are limited to what is statically decidable, and a suite
> passes its ignored-ness to its members (R3).** See FR-051-AC-27.

> **CR note (never-run and unread criteria, PLAT-3192/3193):** `coverage` and
> `matrix` disagreed: a test that never runs backed a row (AC-88 ends that),
> and a requirement with a misspelled criteria heading dropped out of the
> counts with only a warning (AC-89).

> **CR note (omissions that a strict verdict passed, PLAT-3545/3529):** a
> requirement whose criteria table has no row is in no count, and a strict
> `coverage` or `matrix` passed without a word about it (AC-90). Two
> requirements with one number, also when they say the opposite, were both
> backed by the same test (AC-91). `validate` named both already.

> **CR note (one criterion of two requirements, PLAT-3581):** AC-87 left one
> criterion id in two documents without a finding. A second requirement could
> then state the opposite under the number of the first one, and one test
> backed both rows (AC-92).

> **CR note (plain sentences under an optional heading, PLAT-3582):** AC-89
> also refused a requirement whose optional `Constraints` section says in one
> sentence what cannot be tested one by one. The module calls that section
> optional, so only text that numbers a criterion is unread (AC-93).

> **CR-188 (2026-09-27, PLAT-1077, quire-cli#103 SR-065 FND-001):** the
> `quire matrix` renderer (quire-cli FR-026) must show each criterion's
> statement, and must not re-derive obligations or re-read documents to get
> it. AC-48 is amended so a criterion entry also carries `statement` — the
> obligation's own statement text, verbatim and untruncated, exactly as
> [FR-053](./FR-053-obligation-record.md)'s `Obligation.statement` already
> holds it. A field copy, not a new computation.

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-050-AC-53 | A fixture with one declared `Withdrawn` verification row, one live Complete unbacked row and one Planned unbacked row reports only the two live rows as unbacked and only the Complete row as a status lie. The retired row retains its exact id, statement/reason, authored cells and locus in `retired_rows`, and its minted record remains unbacked with `retired: true`; live totals and separate retired totals reconcile with the minted records. The mixed scope fails `--strict` because of the live Complete row; the Planned row is strict-exempt. | Test |
| FR-050-AC-54 | A nonempty all-retired fixture passes `--strict` when no other strict premise fails; the same scope with no declared targets still fails the empty-population premise. A fixture with only live unbacked rows continues to fail. An incomplete explicit evidence inventory still fails beside retired rows. | Test |
| FR-050-AC-55 | Only module-declared exact normalized retirement values and the existing selected `retired` status class retire a row. A misspelled value, a retirement word appearing only in Criteria prose, an undeclared `Withdrawn`, and a live row sharing another document's retired id remain live. A referenced target is not retired by a retiring row. Blank retirement vocabulary values or overlap with `no_source_symbol` fail module load. | Test |
| FR-050-AC-56 | Retired obligations remain in the computed matrix with their complete statement, authored method and actual binders, and computed status `retired`. Configured retirement markers produce no uncatalogued-verification-method warning; unknown methods still do. Retiring a row does not add a source binder or turn its backing fact true. | Test |
| FR-050-AC-57 | A fixture using the existing declared retired status marker receives the same retirement treatment as a declared verification-cell retirement. Repeated reports are byte-identical; a model declaring no retired rows emits no additive retired keys and preserves its prior live counts, unbacked rows and status lies. | Test |
| FR-050-AC-58 | A Test Matrix's `AC → TC Coverage Audit` tables (those headed `AC`) map exactly the criteria that are declared and defined. Every criterion that a Requirements Traceability coverage row declares by range (`AC-1..28`, `AC-1..AC-3`, a list continuation `AC-1..2, 4..8`; a parenthesised note declares nothing), and every criterion a requirement document defines (a bold `**FR-nnn-AC-n**` anchor or a leading `FR-nnn-AC-n` table cell), SHALL have a row whose first cell names it; a range row (`NFR-012-AC-1..5`) names each id it spans. A criterion with no row is one error naming it and every place that declares it. The converse is an error too: an audit row, or a coverage-range id, naming a criterion no requirement document defines. A criteria cell the check cannot read in full (a reversed or oversized range, an unrecognised range form, a lowercase `ac-`) is an error and never a smaller declaration. A criterion is not live, and needs no row, when its document statement is a tombstone marker (`RETIRED`, `Removed:`, or the bare word `Withdrawn.`). A coverage row that is struck through or whose status cell begins `RETIRED` declares no range, but a criterion its document still defines as live keeps needing a row. A live statement that merely begins with the word "Withdrawn" is live. This tombstone marker is the document's own statement that an id is not a criterion; it is not the module-declared verification retirement of FR-050-AC-55, which decides whether a declared verification row is retired. The check is a function of the matrix and document text (`audit_table::audit_gaps`), a library function over any one matrix text and its requirement documents' texts. `make validate` does not run it: this repository keeps no hand-written matrix. | Test |
| FR-050-AC-59 | Coverage computed over a symbol graph that records an unavailable language ([FR-051](./FR-051-source-symbol-extraction.md)-AC-29: the build holds no adapter for a language in the tree) is refused with an error naming the language, never returned as a report whose counts silently omit that language's evidence; a graph with no unavailable language is unaffected (CR-201, PLAT-874). | Test |
| FR-050-AC-60 | A trace target's `from` selects `table_row`, `list_item`, or `heading`; when omitted it behaves as `table_row`, preserving existing table-target declarations. All sources remain limited to the target's selected archetype and `section`. `table_row` continues to read ids from its declared `id_column` using the existing table behavior. `list_item` applies its declared pattern to list-item text, and `heading` applies its declared pattern to heading text; for either source, capture group 1 supplies the id. A non-table source declaration with a pattern that does not compile or has no capture group 1 is rejected at module load rather than yielding partial ids. | Test |
| FR-050-AC-62 | When a loaded module declares a Rust `trace_tags.implements` form with `syntax: rust_attribute`, every Rust source binding made by a Rust `trace_tags.implements` form of that same module that declares no `syntax` (a textual implements use with no `syntax`) yields one finding in `CoverageReport.diagnostics` under reason `legacy-implements-form` at FR-057 severity `warning`, naming the file, the 1-based line the legacy text sits on, the qualified symbol, and the exact replacement text. The replacement text is rendered from the `template` of the first declared `syntax: rust_attribute` form that declares one, with the ids that occurrence binds as separate quoted literals joined by a comma and a space, matching ix-trace-rs (`#[implements("FR-007-AC-2")]`; two ids give `#[implements("FR-007-AC-1", "FR-007-AC-2")]`); when no `syntax: rust_attribute` form declares a template, no finding is emitted. Forms are identified only by their declared `syntax` and `template`, never by name, so renaming every form changes no finding. The legacy occurrence keeps binding exactly as before and its relations and counts are unchanged: the finding adds a record and moves no total. The finding is diagnostic-only. A module declaring no `syntax: rust_attribute` implements form, a binding made by a `syntax: rust_attribute` form, and a non-Rust binding yield no such finding, and the finding adds no binding path (CR-209, PLAT-1170). | Test |
| FR-050-AC-63 | A `table_row` trace target's `id_column` accepts **one column name or several**, on that one key: a scalar as before, or a sequence. Matching follows the `section:` grammar ([FR-050](./FR-050-declarative-coverage-computation.md)-AC-34) for `*` — an entry containing `*` matches any run of characters, including none, and no other metacharacter is introduced — but the comparison is the one `id_column` has always used: **both exact and `*` entries match a header ignoring ASCII case**, and the heading normalization that drops section numbers applies to section headings only, never to column headers (a column header is compared as written, trimmed). A table contributes the ids of every header that matches any declared entry, in column order within each row; a header matching more than one entry is read once, and a row whose matched columns hold the same id contributes that id once, while distinct ids each mint. A target declaring one exact name reads only the columns that name selects and never starts reading another. An empty sequence or a blank entry fails module load naming the declaration, and a one-name declaration round-trips back out as the scalar it was authored as. The `id-column-matches-nothing` record ([FR-050](./FR-050-declarative-coverage-computation.md)-AC-33) fires for a found table only when **no** declared entry matches any header, and its message names every entry declared. Consumers that read a target's `id_column` as one column are not widened: a target whose `id_column` is a sequence or contains `*` fails module load, naming the declaration, when an `obligations:` source binds it by `target:` (which also covers retirement reconciliation, which resolves through that same binding); and a row-binding declaration joins only a target whose `id_column` is a single name without `*`, so a sequence or wildcard target is never its join partner. This applies to the `table_row` source only; `list_item` and `heading` sources declare a pattern, not a column ([FR-050](./FR-050-declarative-coverage-computation.md)-AC-60). | Test |
| FR-050-AC-64 | An unbacked row is strict-exempt when its status text matches `planned`, `blocked` or `parked` under the Strict exemption rule: ASCII case-insensitive, leading non-ASCII-alphanumeric marker characters and a trailing qualifier ignored, whole-word only. Rows `Planned`, `BLOCKED`, `🚧 Parked`, `Blocked: awaiting PLAT-9` and `plannedé` are exempt; `unplanned`, `plannedly`, `In Progress`, `Pending`, a blank status and a row with no status column and no referencing row are not. The match reads the reference's own `status_column` when declared, else the global column, whether the vocabulary classes the value as `pending` or leaves it undeclared. A reference row with no status cell takes its exemption from the rows that reference it: exempt when every referencing row that has its own status cell is `🚧 planned`; not exempt when those rows are mixed; not exempt when no such row references it. | Test |
| FR-050-AC-65 | The report counts exempt rows separately: `totals.strict_exempt_unbacked` (integer, omitted when zero) and `strict_exempt: true` on exactly the exempt `unbacked_rows` records, both optional keys of `schemas/output/coverage-v1.schema.json`, so an exempt payload validates against it. Exempt rows stay in `unbacked_rows` with identity, locus and target unchanged and in the census totals, and never inflate or reduce the non-exempt count. A report with no exempt rows serializes byte-identically to one produced before this rule, and repeated runs are byte-identical. `quire coverage` prints `strict-exempt unbacked rows (planned/blocked/parked): N` on its own line when N is nonzero (quire-cli). | Test |
| FR-050-AC-66 | The strict verdict and an `error`-promoted `coverage:unbacked-row` count only non-exempt unbacked rows. `quire coverage --strict` exits 1 when a non-exempt unbacked row exists, including a corpus mixing exempt and non-exempt rows, and exits 0 when the only unbacked rows are exempt, including with `coverage:unbacked-row` promoted to `error`. A live Complete row without evidence, an incomplete explicit evidence inventory, and the same scope with no declared targets (the empty-population premise) each still fail `--strict`. The exemption applies identically on the FR-078 evidence path. Default severities and `--severity coverage:unbacked-row=off` yield the same exempt count. A `WaiverPolicy::Accept` strict decision on the evidence path also leaves waived rows out of the verdict (FR-078-AC-8); the exempt count does not include them. | Test |
| FR-050-AC-67 | A test source symbol that can run carrying a direct trace marker for a live criterion binds to that criterion, whether or not a declared test-matrix row cites it; matrix rows do not gate criterion-level backing. One or more such binders makes the criterion `tagged` under AC-49, and the engine emits no `criterion-tagged-outside-row` finding for that marker. A declared reference constrains its target only when it scanned at least one row and that row's target is a test case — an id another declaration cites as a target, as a `Verification` cell cites a test case. Rows of any other kind, such as inspection rows, never constrain and add no constraint of their own. | Test |
| FR-050-AC-68 | When a criterion id has a source claim that does not provide backing, its `coverage_matrix` criterion carries an `unbacked_claims` array with one entry for each occurrence for which FR-051-AC-49 emits `trace-id-outside-marker` (reason `unmarked-trace-id`). A direct criterion marker is not an unbacked claim merely because no declared matrix row cites it. Each entry contains exactly `reason`, `id`, `path`, `line`, and `symbol`: `reason` is `unmarked-trace-id`; `id` is the criterion id; `path` is repo-relative; `line` is 1-based; and `symbol` is the qualified source symbol, or the file path for a module-header occurrence. Entries are ordered by `(path, line, symbol, reason, id)` and identical `(reason, id, path, line, symbol)` entries are deduplicated. The field is omitted when no such claims exist. The strict `schemas/output/coverage-v1.schema.json` `$defs.CoverageMatrixCriterion` accepts this optional field and constrains it to an array of closed record objects with the stated required fields and `reason` enum; a payload with claims and one without claims both validate. Entries are diagnostic-only: they do not enter `binders`, alter the criterion's computed `status`, change backing totals, or change the strict verdict. `coverage_matrix` JSON from `quire matrix` and `quoin matrix` carries the entries. | Test |
| FR-050-AC-69 | The coverage report carries `ignored_source_files` (integer, at least 1): the count the symbol walk reports of supported-extension, non-hidden source entries removed by a repository ignore exclusion (FR-051 Source walk, rule 3, FR-051-AC-55), those under an ignored directory included. It is distinct from `excluded_source_files` (AC-24), which counts only `source_exclude`, template-tree and ignored-Go-file (FR-051-AC-110) removals, and a path is counted in at most one of them. The key is omitted, never `0`, when nothing was removed, and a report with the key omitted serializes byte-identically to one from an engine predating it (AC-7); the report's published schema admits it as an additive member (FR-055-CON-3) (CR-423, PLAT-1793). | Test |
| FR-050-AC-70 | A trace target MAY declare `from: frontmatter_id` and omit `section`, `id_column`, and `pattern`. It resolves each non-empty frontmatter `id` from documents of its declared archetype, honoring model and target exclusions; it emits one `minted_targets` record per selected document with that document's id and path, and does not inspect a body section. A `frontmatter_id` declaration combined with `section`, `id_column`, or `pattern` is rejected at module load. Existing `table_row`, `list_item`, and `heading` declarations retain their current behavior. A reference to an id on a matching typed document resolves, while a reference to an absent id is reported as `dangling-trace-reference`; a missing required archetype is reported as `archetype-matches-nothing`, and an optional target does not report that absence (CR-425). | Test |
| FR-050-AC-71 | A table-row trace target MAY name a parent target and a column carrying each row's parent id. The engine `CoverageReport` serializes a separate `parented_target_groups` field with one group per minted parent id, including a parent with no child rows; each group carries its parent identity and sorted child ids. The public `quire matrix` projection exposes these groups separately from its obligation-only `coverage_matrix`. A parent with no child is reported as a warning. Existing obligation-only `coverage_matrix` rows are unchanged. | Test |
| FR-050-AC-72 | A trace target MAY require each minted id to be referenced by at least one named `document_references` kind. Every unmatched id is reported as a warning in `CoverageReport.diagnostics`, while a referenced id produces no warning. These diagnostics do not change the command exit status. | Test |
| FR-050-AC-73 | A declared unique-id table assertion fails bundle validation on a duplicate id in one document and names that id. A declared all-pairs unequal assertion between named table targets fails bundle validation when selected cell values are equal within the same document and names both rows; equal values in different documents or in an unselected column do not fail. Clean controls validate. | Test |
| FR-050-AC-74 | A parent-group rule reports one diagnostic per parent when it has one or more children and every child value in the declared column equals the configured value. Mixed, nonmatching and empty child groups do not receive this warning. It is diagnostic-only and does not change exit status. | Test |
| FR-050-AC-75 | Where a module declares `Withdrawn` as a retirement value and no reference declaration reads the table, a constraint row whose method cell is `Withdrawn` and a metric row whose method cell is `Withdrawn (owner decision)` each carry `coverage_matrix` status `retired` and appear in `retired_rows` with their authored cells; the retired constraint target counts in `totals.retired` and not in `totals.total`; the metric row changes no total; a live `Test` row in the same table stays live (PLAT-2059). | Test |
| FR-050-AC-83 | (PLAT-2901) Each repeated frontmatter key of a document that the model does not exclude is one diagnostic with reason `repeated-frontmatter-key`, the path, the line of the repetition and the key as its value. The document and its criteria stay in the report. | Test |
| FR-050-AC-84 | (PLAT-2873, PLAT-2901, PLAT-2192) The strict verdict on a report that leaves something out is a failure, whatever its counts are: `strict_decision` rejects a report with an `id-outside-id-column` diagnostic or an `obligation-row-states-nothing` diagnostic that has a value with the inherited cause `unread-rows`, including when a bordered obligation table has a row missing its leading pipe and later records that would otherwise be lost, and one with a `repeated-frontmatter-key` diagnostic with the inherited cause `repeated-frontmatter-keys`, and one with a `repeated-row-id` diagnostic with the inherited cause `repeated-row-ids`. | Test |
| FR-050-AC-76 | For each status-column near miss reported under AC-43 and AC-46, coverage JSON carries one `skipped_status_assessments` record with the reference, scope-relative document, section, 1-based header line, selected status column, selector's configuration path, and observed headers. The records follow the existing scan diagnostic order. The field is omitted when no assessment was skipped, including when the selected column matches or the table has no status axis. Those reports retain their existing bytes. The existing diagnostic, row classification, and coverage verdict are unchanged. | Test |
| FR-050-AC-80 | A document that was not read is in none of the report's lists and counts, so `CoverageReport.unread_documents` names it with the path, reason and message of [FR-024](./FR-024-parallel-repo-walk.md) (AC-13 to AC-15), ordered by path. The key is absent when every document was read, and it is an optional key of `schemas/output/coverage-v1.schema.json`. | Test |
| FR-050-AC-81 | The strict verdict on a report with unread documents is a failure, whatever its counts are: `strict_decision` rejects it with the inherited cause `unread-documents`, and the report's own check (FR-024-AC-17) fails. | Test |
| FR-050-AC-82 | A source file or directory that the extraction could not read ([FR-051](./FR-051-source-symbol-extraction.md), AC-81) is named in `CoverageReport.unread_sources` with its path, reason and message, ordered by path. The key is absent when every one was read, and it is an optional key of `schemas/output/coverage-v1.schema.json`. The strict verdict on such a report is a failure with the inherited cause `unread-sources`, whatever its counts are. | Test |
| FR-050-AC-47 | The report carries a `coverage_matrix` whose population is exactly the [FR-053](./FR-053-obligation-record.md) `Obligation` records the module's declared `obligations:` sources produce (`obligation::derive` on the legacy path; the supplied FR-053 selected inventory on the explicit FR-078 evidence path) — never a `MintedTargetRecord` by itself. Each obligation becomes one criterion, grouped by its own `document` field into a `requirements[]` entry per distinct document. Its criterion population is built only from those obligations; document-reference declarations and auxiliary trace-target sources cannot add criteria. Existing criteria MAY receive retirement metadata by an exact join on their own document, row locus and own id as specified above; this join changes lifecycle status only, never population, identity, statement, method or actual binders. A fixture corpus whose module declares an `obligations:` source over its FR/NFR documents, with tagged tests and no `spec/tests.md` (or any other matrix file) at all, yields a `coverage_matrix` listing one criterion per obligation. The identical fixture with a `spec/tests.md` added — and the module declaring no `obligations:` source that reads it — yields a byte-identical `coverage_matrix`, because the matrix file mints no obligation regardless of whether it mints a `test-case` trace target. A module declaring no `obligations:` source at all yields an empty population (FR-050-AC-51). An obligation's own id — including one minted only as an obligation, such as an NFR-metric id rendered from a module's declared `id_format` (`{document}-M-{row}`, FR-053) or a combinatorial source's rendered id (FR-061), with no corresponding minted trace target — joins the population a `verifies` relation resolves against exactly as a minted trace target's id already does; a tag naming such an id is therefore never reported in `untracked_symbols` or `unmatched_tags` (R2, reversing prior behavior). | Test |
| FR-050-AC-48 | A `requirements[]` entry carries `document` (the obligation-group's scope-relative path) and `criteria[]`, ordered by `document` — the same path every other list on this report already sorts by. A criterion entry carries the obligation's own `id`, its own `statement` verbatim and untruncated (CR-188), its declared `method` when the obligation states one, a `binders` list, and the computed `status` (FR-050-AC-49); criteria within one requirement are ordered exactly as `obligation::derive` already orders its output (declaration order, document path, row ordinal), restricted to that document. A `binders` entry is one per distinct `(path, line, column)` `verifies` relation bound to the criterion's id and scoped to the project that owns the criterion document, so a nested project's test cannot bind an outer project's same-id criterion. There is one exception. A qualified id (NFR-140) in a project of the named member that states the id binds the criterion of that project; from anywhere else it binds the criterion of the project that contains every other project of the member that states the id, and no criterion when there is no such project. For this exception, a document outside every `spec` folder counts to the project around it, and only when no document in that project's `spec` folder states the id. The `(path, line, column)` triple is the binding symbol's identity as its own declaration site, not its qualified name, since [FR-051-AC-21](./FR-051-source-symbol-extraction.md) makes a TypeScript registration's qualified name ignorant of its enclosing suite, so two identically-titled `it(...)` calls in different `describe` blocks of one file are two distinct declaration sites that must not collapse into one binder. Each entry carries the binding symbol's repo-relative path, 1-based declaration line, 1-based declaration column ([FR-051-AC-23](./FR-051-source-symbol-extraction.md)), qualified name, `SymbolKind` label, and whether [FR-051-AC-27](./FR-051-source-symbol-extraction.md) marks it ignored — deterministically ordered by `(path, line, column, qualified_name, kind)`. A criterion with zero source binders carries an empty `binders` list, never an absent key. In explicit FR-078 evidence mode a separate `record_binders` list carries accepted qualified record/run locators, target identity and provenance, never source declaration sites; rejected/absent acts are exposed in the report's `evidence_results`. The additive record fields are omitted on the legacy no-evidence path. | Test |
| FR-050-AC-49 | Each criterion carries a computed `status`, exactly one of `retired`, `tagged`, `untagged`, `tagged-by-ignored-test`, `gated`, `method-without-symbol`, `inspection-record` (FR-050-AC-85), or (only in explicit FR-078 evidence mode) `qualified-record` — never read from an authored column. Explicit retirement yields `retired` first, preserving every actual binder and making no qualification claim. For live criteria, one or more accepted record binders yields `qualified-record` first, preserving every source binder. Without accepted record binders, `method-without-symbol` applies when the criterion's declared `method` is in the module's declared `no_source_symbol` vocabulary (mirroring FR-050-AC-16), regardless of binder count, and wins over the four source-tag cases. Rejected records never create binders or change the source-only status rule; their strict outcomes remain separately visible. Otherwise: zero binders is `untagged`; one or more binders where every one is marked ignored (FR-051-AC-27) is `tagged-by-ignored-test`; one or more binders where at least one is neither ignored nor gated is `tagged`; otherwise `gated`, that is, the criterion is backed only by tests that run under some condition. Status is computed independently per criterion. | Test |
| FR-050-AC-88 | (PLAT-3192) A `verifies` relation from a test that never runs (`ignored`, FR-051-AC-27) backs nothing: its minted record is not `backed`, the rows it alone would back are unbacked rows and a `complete` status over them is a status lie, so a strict verdict fails as for an untagged criterion. A running binder beside it backs the criterion. A gated binder backs it, and `coverage_matrix` reports the status `gated`. The binder entry is kept with `ignored` or `gated` set. The assurance export carries no `verifies` relation from a test that never runs. | Test |
| FR-050-AC-89 | (PLAT-3193) A requirement document whose criteria were not read is named in `CoverageReport.unread_documents` with reason `criteria-not-read`, so a strict verdict fails under FR-050-AC-81. That is a document selected by a trace target that an `obligations:` source reads, where the target's required section matches no heading, its matched sections hold no table, or their tables have no declared id column. It is also a document of an archetype that an `obligations:` source reads that holds a table with at least one row under a heading that is no declared section and differs from one by at most two character edits, so a second or an optional section that is misspelled is named too. | Test |
| FR-050-AC-90 | (PLAT-3545) A document that states criteria for an `obligations:` source, whose declared sections hold at least one table and no table row, is named in `CoverageReport.unread_documents` with reason `criteria-not-read` and a message that its table has no row, so a strict verdict fails under FR-050-AC-81. A document with at least one row in one of the tables is not. | Test |
| FR-050-AC-91 | (PLAT-3529, PLAT-3545) Each document that states criteria for an `obligations:` source and has the `id` of another such document earlier in path order is one diagnostic with reason `repeated-document-id`, its path, the id as its value and the first document in its message. `strict_decision` rejects such a report with the inherited cause `repeated-document-ids`. The rows of each stay in the counts. | Test |
| FR-050-AC-92 | (PLAT-3581) A criterion id that an `obligations:` source reads through its trace target in two documents with different ids is one diagnostic with reason `repeated-row-id` for each document after the first in path order: the path, the line of the row and the id as its value, with the first document and its line in the message. The words of the rows do not matter, nor does the target: an id below `Acceptance Criteria` of one document and `Constraints` of another, or of the same document, is found too. `strict_decision` rejects such a report as under FR-050-AC-87. The rows stay in the counts. An id of a target that no such source names gives none. | Test |
| FR-050-AC-93 | (PLAT-3582) An optional section that holds no table is no unread criteria under FR-050-AC-89 when its text numbers no criterion: `Constraints` with plain sentences, or a list without numbers, states nothing that could be counted. The diagnostic `section-holds-no-table` stays. A line numbers a criterion when it begins, after list signs and at most one word, with an id before a colon (`CON-1:`, `Constraint CON-1a:`, `AC 1:`), or with an id whose letters begin the heading or are the initials of its words (`C1.`, `**CON-1**`). An id of the document with such letters numbers one anywhere. A line that begins with a name such as `SHA-256` or `ISO-27001`, also before a colon, or with the id of another requirement, does not. The document is then named and a strict verdict refuses as before. So it is in each case below a heading that a required target of another document type states its criteria under, such as `Acceptance Criteria`, and for a required section. | Test |
| FR-050-AC-94 | (PLAT-3594) A heading that is the name of a section below which another document type has to state criteria, with a colon or a note in brackets behind it (`Acceptance Criteria:`, `Acceptance Criteria (AC)`) or at most two character edits away, names the document as unread under FR-050-AC-89 when any text stands below it, a table or sentences. | Test |
| FR-050-AC-85 | (PLAT-3051) A criterion that would be `untagged` is `inspection-record` when, among the rows of `Inspections` documents that name it in the column of a reference declared for the archetype `Inspections`, at least one has the verdict `Pass` and none has the verdict `Fail`. A `Fail` row excludes it whatever the order of the rows and documents; a `Waived` row neither counts nor excludes; a row of any other document counts for nothing. An id written after a `/`, such as `other-repo/NFR-012-AC-1`, names another bundle's criterion: the row neither counts nor excludes it here. The status says that a record is kept: it adds no binder, leaves `unbacked_rows`, `status_lies` and strict verdicts as they were (FR-078), and the relation report counts it as `untagged`. A tagged, retired, qualified or `method-without-symbol` criterion keeps its status. | Test |
| FR-050-AC-86 | (PLAT-2726) `compute_with_declared_ids` returns the coverage report that `compute` returns, and the set of every declared id: the id of a source target's row, of a `reference-only` target's row, of a declared reference's row and of a derived obligation, tagged or not. It does not hold an id that a reference cell only cites, nor an id of a tag that names nothing. No id in it is in `untracked_symbols`. The set is for library consumers and is no member of the report. | Test |
| FR-050-AC-87 | (PLAT-2708) An id that one counted trace target mints on more than one line of one document is one diagnostic with reason `repeated-row-id`, the path, the line of the first repetition and the id as its value. The rows stay in the counts. One id in two documents, or minted by two targets, gives none, except under FR-050-AC-92. | Test |
| FR-050-AC-50 | A range — two id-shaped tokens joined by a bare `..`, in same-prefix (`FR-034-AC-1..FR-034-AC-5`), differing-prefix (`FR-034-AC-1..FR-035-AC-2`), or short-suffix (`FR-034-AC-1..5`) form — written inside a source marker or inside a textual `implements` use (`/// Implements: FR-001..FR-003`), binds no id: it is never expanded (unlike a document-reference cell's `expand_ranges`, FR-050-AC-12, a distinct, declaration-scoped normalization of authored table cells, not of source tags) and mints no `verifies` relation for any id in it, including its own endpoints. **This changes existing behavior intentionally:** a marker range used to mint one relation for the literal range string, which landed in `untracked_symbols`. That stops. `totals`, `unbacked_rows` and `backed` counts can therefore change for a corpus that has one. The finding is reported once per occurrence, in `CoverageReport.diagnostics` under reason `range-in-trace-tag` at FR-057 severity `warning` (advisory-first), naming the file, the 1-based line, the qualified symbol and the literal range text; it appears in neither `untracked_symbols` nor `unmatched_tags` — the range finding replaces both for that text. Every criterion in the range keeps whatever status its other binders make it — `untagged` when it has none. | Test |
| FR-050-AC-51 | `coverage_matrix` serializes deterministically: two runs over an identical corpus, model and source tree emit byte-identical JSON for the field. It is present whenever the derived obligation population (FR-050-AC-47) is non-empty — including when every criterion in it computes `status: untagged`, which is the honest answer, not an absent field — and omitted entirely, under FR-055-CON-3, when a module declares no `obligations:` source and so derives none. | Test |
| FR-050-AC-45 | A document reference MAY declare a nonblank `status_column`; omission uses the existing global `traceability.status.column` and serializes identically. An override requires a declared global status vocabulary. Blank, non-string (including explicit null), or vocabulary-less overrides fail module loading; semantic validation names the reference declaration and field, while shape errors retain the loader's authored field location. | Test |
| FR-050-AC-46 | Each reference's explicit or default selected column drives missing-column diagnostics, unknown-status census (including backed rows), and complete-but-unbacked classification consistently using the unchanged global vocabulary. An absent explicit selection never falls back to the global column; the existing status-shaped-header diagnostic names the effective selection and its actual configuration key. Default-only behavior remains unchanged. | Test |
| FR-050-AC-1 | A manifest `traceability:` section declaring trace targets, document references, a status vocabulary, and a trace-tag grammar loads, and the `Registry` exposes the declared model. | Test |
| FR-050-AC-2 | A malformed `traceability:` section fails module load like any other manifest shape error; an absent section loads and marks the model undeclared. | Test |
| FR-050-AC-3 | A live reference row whose trace target has no backing `verifies` relation appears in the report's unbacked rows with the row id and its target id. When its row ID names a module-derived obligation, source backing requires a `verifies` relation for that obligation's own ID; a referenced TC or sibling obligation cannot supply it. Other reference rows retain the own-ID-or-referenced-ID rule. Explicit retained evidence continues to require FR-078's accepted exact row binding. | Test |
| FR-050-AC-4 | A live row whose status classes as `complete` with no backing source symbol appears in the report's status lies; the same row with a backing symbol does not. | Test |
| FR-050-AC-5 | A source symbol whose trace tag resolves to no declared target, no reference row, and no derived obligation id (CR-187, R2) appears in the report's untracked symbols with its file and symbol name; a tag naming a derived obligation's own id does not. | Test |
| FR-050-AC-6 | The report carries per-minting-document live backed/total and separate retired counts, and their sums equal the corresponding bundle-wide totals. | Test |
| FR-050-AC-7 | Repeated `quire coverage` runs over identical corpus, model, and source inputs emit byte-identical JSON. | Test |
| FR-050-AC-8 | A fixture module with a non-ISO vocabulary (different archetype, id pattern, and status values) obtains a correct rollup from its own declaration, with no engine change. | Test |
| FR-050-AC-9 | When no active module declares a traceability model, `quire coverage` exits non-zero with a diagnostic naming the missing declaration. | Test |
| FR-050-AC-10 | A status cell carrying a trailing note (`✅ Complete`) classes by its leading marker, and a value declared in the `retired` class classes as retired rather than unknown. | Test |
| FR-050-AC-11 | A declared `vocabularies.test_type` is exposed on the `Registry` as the core values plus the module's extensions, and is the same list a matrix contract validates against. | Test |
| FR-050-AC-12 | With `expand_ranges` declared, `FR-001..FR-003` resolves as three references; with `strip_annotations` declared, `FR-022-AC-5 (superseded by FR-030)` resolves as one. Both are off unless declared. | Test |
| FR-050-AC-13 | A report over a corpus whose documents carry criteria contains a `criteria` entry per contributing document and the two new totals; a corpus whose documents carry none contains an empty `criteria` list and serializes byte-identically to a report from an engine that predates the field. A document the model-level `exclude:` matches contributes no entry, is counted in neither total, and is not body-parsed. | Test |
| FR-050-AC-14 | A declared model that mints zero trace targets is reported distinctly from full coverage — never as `100%` — and `quire coverage --strict` exits non-zero on it. | Test |
| FR-050-AC-15 | A trace target or document reference declares exactly one origin, `archetype:`, and MAY declare `exclude:` path globs; excluded documents mint no ids and contribute no reference rows. The model MAY additionally declare a model-level `exclude:` whose matching documents mint no trace ids, contribute no reference rows, and are not classified for criteria; it scopes every declaration in addition to that declaration's own, merges across modules as a union, has its patterns compile-checked like any other, and leaves the model undeclared when it is all a module declares. Document validation is unaffected. | Test |
| FR-050-AC-16 | A module MAY declare which test-type values mint no source symbol; an unbacked row carrying one is reported as a no-symbol row rather than a status lie, stays listed as unbacked unless exact FR-078 qualified record backing is accepted, in which case it leaves the unbacked and no-symbol lists and is represented by the separate record-binder channel, and a module declaring none reports exactly as before. | Test |
| FR-050-AC-17 | The two roots derive from one `--scope` and stay distinct: repo-root files (`README.md`, `CHANGELOG.md`, `plan/*.md`) are never read as documents, the code walk never enters the document root, the minted-id set over a compliant repo is byte-identical to a pre-split run, and a scope with no `spec/` directory exits with a diagnostic naming the missing root (CR-045). | Test |
| FR-050-AC-18 | During coverage computation, a corpus document whose archetype no trace target, document reference, or grammar binding names has its body left unmaterialised; a declared archetype's body is parsed; selection is decided on the header tier and never by filename; a module declaring no `traceability:` model still errors (`ModelUndeclared`) before any selection; and the report is byte-identical to a full-parse engine's (CR-049). | Test |
| FR-050-AC-19 | A declaration that selects nothing is reported in `CoverageReport.diagnostics` and as a `quire validate` warning, never in silence: a declared `archetype:` that no loaded module declares is reported whatever the corpus holds, one that a loaded module declares and no corpus document has is reported as FR-050-AC-36 states, and a model declaring no `trace_targets` is reported as minting nothing. `quire coverage` and `quire validate` report the same machine token for the same finding. The list is empty — and the key absent — for a model whose declarations select, so FR-050-AC-7 byte-identity holds (CR-054, amended CR-059, narrowed CR-062, amended CR-432). | Test |
| FR-050-AC-20 | RETIRED: A checked-in whole-report snapshot of a fixture corpus is byte-diffed on every test run. | Withdrawn |
| FR-050-AC-21 | A reference row whose authored status value the declared `traceability.status` vocabulary classes as none of `complete`, `pending`, `failed` or `retired` is reported in `CoverageReport.undeclared_statuses` with the declaration, the document, the row id and the authored value verbatim — whether or not the row is backed. A corpus whose every status value is declared reports an empty list, the key is absent from the JSON, and the payload is byte-identical to a report from an engine predating the field. The list does not affect `totals`, and `--strict` does not gate on it (CR-083). | Test |
| FR-050-AC-22 | The model MAY declare `source_exclude:` path globs under the **code** root; a source file matching one yields no symbols and no trace bindings, a non-matching glob leaves the extraction byte-identical, and the document walk's `groups` and `totals` are unaffected either way. The key merges across modules as a union, has its patterns compile-checked at module load like every other glob list, and leaves the model undeclared when it is all a module declares. It can only subtract: a `source_exclude` of `spec/**` neither un-excludes the document root nor admits anything under it (CR-085). | Test |
| FR-050-AC-23 | A trace id that is the row id of a **status-carrying** reference row and is bound by more than one distinct source symbol — distinctness is the `(path, symbol)` pair — is reported in `CoverageReport.shared_trace_ids` with the id and every binding symbol, deterministically ordered by id and inside each record by `(path, symbol)`. An id whose rows carry no status (an acceptance criterion verified by several tests) is never reported. A corpus whose every status-row id is uniquely bound reports an empty list, the key is absent from the JSON, and the payload is byte-identical to a report from an engine predating the field. The list does not affect `totals`, and `--strict` does not gate on it (CR-087). | Test |
| FR-050-AC-24 | The number of source files a declared `source_exclude:` glob removes from the symbol walk, with those of a template tree and the Go files that the `go` command ignores (FR-051 Source walk, rules 1 and 4; FR-051-AC-110), is counted and carried into the coverage report as `excluded_source_files`; a report over a tree from which nothing was removed this way omits the key entirely — never `0` — and serializes byte-identically to a report from an engine predating the field (CR-088). | Test |
| FR-050-AC-25 | A `source_exclude` list containing a pattern that does not compile never partially filters: module load rejects it with an error naming `source_exclude` as the key at fault, and an extraction invoked with globs that bypassed model validation applies **no** glob at all and surfaces a diagnostic naming the offending pattern (CR-088). | Test |
| FR-050-AC-26 | Every row-shaped coverage record — `unbacked_rows`, `status_lies`, `no_symbol_rows`, `undeclared_statuses` — carries the 1-based document line (frontmatter included, the numbering `validate` findings use) of the matrix row it came from, with two unbacked rows in one document reporting different lines; `untracked_symbols` carries the tagged symbol's declaration line. The contract's `line` keys are optional and omitted — never `null` — when unrecovered, so a payload from an engine predating them still conforms and a conformant reader of the prior schema is unbroken (CR-089). | Test |
| FR-050-AC-27 | The coverage report carries the FR-051-AC-19 binding census as `binding_census`, **unconditionally** — present whenever the code walk found at least one evidence symbol, whether or not anything bound, so a reader can tell a healthy premise from a hollow one without waiting for a failure. A language with candidates and zero bound is additionally reported in `diagnostics` under `no-symbol-bound`; a language binding a smaller fraction of its candidates than MP-201's observation boundary is reported under `low-symbol-binding` with both counts and explicit uncertainty rather than a diagnosis. Both records name the language in `value`, declare `traceability.trace_tags`, and name every form that was consulted. A language at or above the boundary is reported in the census and in no diagnostic. Neither record affects `totals`, and `--strict` does not gate on them (CR-093, CR-135). | Test |
| FR-050-AC-28 | The criteria rollup carries the FR-052-AC-18 split: `totals.specific_shaped` alongside `criteria` and `property_shaped` as an all-or-nothing triple, a per-document `specific_shaped` count absent when zero, and a per-document `grounding` map giving, per shape label, how many of its records carry `domain` / `precondition` / `oracle` and how many carry all three. `coverage.specific_shaped` is emitted as its own FR-063 metric over the same denominator as `coverage.property_shaped`, so the two are comparable and the honest figure is findable by name (CR-095). | Test |
| FR-050-AC-29 | A declarative corpus case is data: `{name, issue_ref, tags, input, expect}`, where `input` is a whole miniature repository (module manifest, spec documents, source files) and `expect` names only the facts the case is about. One parameterized test runs every case; each case is uniquely named, carries at least one tracking id, and carries an `issue_ref` naming the filing it regresses. Two runs of a case produce byte-identical reports. `expect` can assert diagnostics that must be **absent** as well as present. | Test |
| FR-050-AC-30 | A corpus benchmark scores declared metrics against checked-in baselines with **ratchet** semantics: better rewrites the baseline, equal holds, worse fails naming the metric and both values. Every metric declares unit / population / method / direction, and a number outside the dictionary is refused. A `gate-zero` metric never ratchets — it is a gate with no tolerance. A corpus entry that cannot be read is **skipped loudly**, and a metric the payload cannot supply is **omitted with its reason**, never scored zero. A corpus entry, or the `module_source`, that declares `require_clean: true` is scored only from a clean checkout, by the ratchet run (`make bench`, `make bench-update`) and the governed export alike, and a dirty tree is refused (FR-050-AC-52). No spec or manifest holds a corpus revision. Reports are deterministic. | Test (`tools/quire-bench/tests/benchmark.rs`, `tools/quire-bench/tests/measurement_export.rs`) |
| FR-050-AC-52 | **Collection** (`make bench` and `make bench-update`, `quire-bench`): A corpus entry that declares `require_clean: true` is scored only when `git status --porcelain=v1 --untracked-files=all`, run at its declared `path`, reports nothing. The status is the checkout's whose working tree holds the path, so a directory inside another checkout is decided by that checkout. A modified, staged or untracked file, or a `git status` that fails (a path inside no checkout), refuses the entry with `<name>: corpus tree is dirty. Refusing to score an input with uncommitted edits.`; an absent path refuses it with `<name>: corpus absent at <path>`. A normal run prints `skip <name>: <refusal>` on stderr and scores the other entries, refusing the run only when none is scored; a strict run fails with `<name>: <refusal>`. When an entry declares no `module` of its own, so that it reads the default module, the `module_source` must declare `require_clean: true`, else the run refuses with `benchmark module_source must require a clean tree`, and a dirty `module_source` checkout refuses the whole run with its own dirty refusal; when every entry names its module, neither check runs. **Governed export** (`make measurement-collection`, `quire-measurements`): each `require_clean` corpus entry and the `module_source` are refused when dirty, and the export collects in strict mode. A clean checkout is scored by the collection and accepted by the export. | Test (`tools/quire-bench/tests/clean_checkout.rs`, `tools/quire-bench/tests/benchmark.rs`, `tools/quire-bench/tests/measurement_export.rs`) |
| FR-050-AC-31 | A cross-corpus sweep snapshots per-repository numbers across the enumerated ecosystem and compares two snapshots as a **distribution**: improved / regressed / unchanged counts, the net gain, and the fraction of that gain contributed by a single repository. A repository the engine cannot read is recorded as unreadable rather than scored zero; a population that moved between snapshots is reported, and the comparison is over the intersection. Gains and regressions are counted separately and never netted into one number. | Test (`scripts/tests/test_overfit_check.py`) |
| FR-050-AC-32 | The benchmark corpus spans **every language the binder binds**, and a corpus entry may declare which metrics it is scored on so it can be carried for language coverage without its content churn thrashing a ratchet. `skeptic.suspicion_rate` — suspicions over evidence symbols examined — is scored per entry: a rate near 100% is a rule misreading a language, not a corpus full of vacuous tests. | Test (`tools/quire-bench/tests/benchmark.rs`) |
| FR-050-AC-33 | A **trace target** that selects a document by archetype and then reads nothing out of it is reported per document, never in silence, under two distinct machine tokens: `section-matches-nothing` when the declared `section:` heading is absent, and `id-column-matches-nothing` when the section is found and the declared `id_column` is not among the table's headers. Each record names the document in `path` and names, in its message, both the value **found** and the value **declared**; the section record additionally names the `id_column` it could **not** check, because the absent heading strands the table before the column is read. Neither is gated on whether any other declaration minted, so a model minting its criteria normally still reports a stranded matrix. A reference declaration — whose section is legitimately optional — and a document carrying the declared heading and column both report neither (CR-117). | Test |
| FR-050-AC-34 | A declaration's `section:` accepts **one heading name or several**, on that one key: a scalar as before, or a sequence. Every named section of a document contributes its own table, in **document order**, and each is checked for the declared `id_column` separately. An entry containing `*` matches any run of characters, including none; an entry containing none is the heading exactly, matched as `query::section` has always matched it — and no other metacharacter is introduced. A one-name declaration selects the same headings it always did, with one measured exception: where a document repeats that heading, every occurrence now contributes where the first alone used to — `tables_of` walks all matching sections while `query::section` returned the first. Measured: **0 of 393** TestMatrix documents repeat the ecosystem declared heading, so the ecosystem is unaffected, but it is a behaviour change and is stated as one rather than as an identity. An empty sequence, or a blank entry, fails module load naming the declaration. When no named section is present the `section-matches-nothing` record names **every** section the declaration tried, and a one-name declaration round-trips back out as the scalar it was authored as (CR-118). | Test |
| FR-050-AC-36 | A required **trace target** whose archetype names no document in the corpus is reported as `archetype-matches-nothing`, naming the declaration and archetype. An optional target is not reported for that absence. When no document in the corpus is of the archetype of any required trace target, the corpus holds no requirement or test document and no target is reported for that absence, except a target whose archetype no loaded module declares (FR-050-AC-19, CR-432). A **reference** declaration is not reported: it does not mint ids. The record names no document, because there is no file to open. The payload shape is otherwise unchanged — a target that matched nothing is still absent from `groups` rather than present with a zero total. | Test |
| FR-050-AC-37 | An id in `untracked_symbols` and an id in `unbacked_rows` that differ only in **zero-padding, letter case or separator** are reported as one `untracked-id-near-miss`, naming **both** spellings and both loci. Zero-padding, case and separator are one class and collapse onto one key, so `TC-1`, `tc_001` and `TC-001` compare equal while `TC-001` and `TC-010` do not. An **exact** match is not reported — the id bound and its row went unbacked for some other reason — and an id matching no row at all is not reported either. No count moves: the two halves were already in the payload, and what is new is the join. | Test |
| FR-050-AC-38 | The report carries one `minted_targets` record per minted row with its id, target declaration, document, 1-based row line and backed state, deterministically ordered by target, document, id and line. The record count equals `totals.total + totals.retired` (an omitted retired count is zero); retired records carry `retired: true` and retain their actual backing. Live records whose state is backed equal `totals.backed`. An empty minted population omits the additive field under FR-055-CON-3 rather than inventing rows; a current CLI advertises the `minted_targets` capability so a census can refuse an older payload instead of inferring row state from `unbacked_rows`, which contains only document-reference rows (#361). | Test |
| FR-050-AC-39 | The report carries one `unmatched_tags` record for every generic trace-id token of a minted kind (FR-051-AC-49: its leading alphabetic prefix is the prefix of an id the declared trace targets minted; every token when none minted) in an evidence symbol's attached annotation block that no declared form bound **on that symbol**. Each record names the trace id, language, repo-relative path, 1-based annotation line and qualified symbol, ordered deterministically by language, path, line, symbol and id. A bound id is absent while an unmatched sibling id on the same otherwise-bound symbol remains; id-shaped text appearing only inside the symbol body is absent. An empty population omits the additive field, and a current CLI advertises the `unmatched_tags` capability so a consumer can join authored-but-unread ids to matrix rows without reimplementing the engine's annotation parser (#362). | Test |
| FR-050-AC-40 | A trace target MAY declare `evidence: reference-only`; omission is exactly the existing `source` posture. A reference-only target still scans and registers every id for declared-reference resolution and dangling-reference checks, but its rows enter no coverage group, total or `minted_targets` record, a source tag naming one cannot manufacture backed coverage, and an absent optional registry emits no minting diagnostic. The posture is module data rather than an engine-known archetype or id prefix, an unknown value fails module load, and the default serializes as it did before the field existed (#363). | Test |
| FR-050-AC-41 | A trace target MAY declare `required: false`; omission is exactly the existing required posture. An optional target whose archetype matches no document emits no `archetype-matches-nothing`. An archetype-matching document that omits an optional target section emits neither `section-matches-nothing` nor `section-holds-no-table` and does not enter the section-hit denominator. If the section is present, its table still mints rows and its id column is checked. An unknown/non-boolean posture fails module load, and the default serializes as it did before the field existed (#327). | Test |
| FR-050-AC-42 | When an `untracked_symbols` id is not itself minted but the active source-evidence model mints exact descendants under that id or its nearest ancestor, the report emits `untracked-id-has-minted-children` at the authored source locus and names the real child ids. For a direct parent it tells the author to tag the exact child that states the verified obligation. For a nested unminted class it explicitly forbids substituting an ancestor's child merely to clear coverage and instead says to correct the authored id or declare a target for its class. It does not back any child, does not hard-code an id class, and emits nothing for an unrelated typo (#328). | Test |
| FR-050-AC-43 | When a reference table has a status-shaped header but not the model's configured `traceability.status.column`, coverage emits `status-column-matches-nothing` at the 1-based table-header line. The record names the reference declaration, document, section, configured column and observed headers, states that status classification was skipped, and directs the author to align the configuration or rename the header without guessing which is intended. A table with the configured column remains quiet and status classification proceeds; a table with no status axis remains outside this check (#341). | Test |
| FR-050-AC-44 | The binding census reads attached annotation blocks and markers only (CR-215, PLAT-847): it carries no count over declaration names, so a test whose own name embeds a trace id adds nothing to `tagged` or `bound`, and no `marker-form-mismatch` or `hollow-denominator` is emitted for a name subpopulation. | Test |
| FR-050-AC-35 | Where no declared section a document **has**, nor a heading below one (AC-33 of FR-049), holds a table, the declaration reports `section-holds-no-table` naming the document, the sections it matched and the sections it declares. One table-less section among others is not reported — a parent heading whose rows live under sub-headings that are declared themselves is ordinary. The record exists because that shape mints nothing while both sibling diagnostics stand down: the section **was** found, so `section-matches-nothing` cannot fire, and there is no table, so `id-column-matches-nothing` has no headers to read (CR-120). | Test |




> **CR-117 note (2026-08-24):** AC-33 is new — the archetype matched and the
> declared table did not. `agent-ix/quire-rs#270`; epic
> `agent-ix/quire-rs#264`.
>
> **The dominant ecosystem failure had no token at all.** `ScanDiagnostic`
> carried exactly one reason, `archetype-matches-nothing`, for the case where a
> declaration names an archetype no document has. The far more common case —
> the archetype matches, the document is selected, and the declared `section:`
> is one word off — went through `rows_of`'s `let Some(sec) = … else { return
> Vec::new() }` and produced **nothing**: no finding, no path, no message. The
> only symptom was a smaller denominator, which reads as a repository with
> fewer tests.
>
> **[RAN]** across 239 repositories: **3,514 TC ids in 88 repositories** mint
> nothing for this reason. Those repositories report **6.77%** of rows backed
> against **32.55%** for repositories whose heading matches — so the defect
> does not merely hide ids, it makes the repositories carrying it look like the
> repositories doing the least testing.
>
> **Two tokens, not one, and the reason is measured.** The two faults were
> first reported as producing indistinguishable payloads. Diffed key by key,
> they differ in exactly one field: a wrong **section** strands the whole table
> and `unbacked_rows` is empty, while a wrong **id column** reads the table and
> mints a row whose `row_id` is `null`. `totals`, `groups`, `diagnostics`,
> `binding_census`, `metrics` and `criteria` are byte-identical. The one field
> that differs is not on any coverage summary. So a single "something matched
> nothing" sends a reader of `agent-ix/identity` — where both faults sit on one
> document — to edit the heading, and leaves all 606 ids stranded.
>
> **Scoped to trace targets, and that is load-bearing.** A *reference*
> declaration's section is legitimately optional: the ecosystem's
> `functional-coverage` reads `## Functional Requirement Coverage`, which the
> matrix template emits only when it has content. Diagnosing its absence would
> fire on every well-formed Test Matrix in the corpus — the failure mode that
> killed two diagnostics during CR-094. A trace target's section is not
> optional: it is the whole of what the declaration selects the document for.
>
> **CR-432 (PLAT-3039).** A corpus that holds only other records (architecture,
> security, governance) has no requirement or test document, so a missing
> `FR`, `NFR`, `StR` or `TestMatrix` population is not a fault there. The gate
> reads the corpus population, not what minted: one document of any required
> trace target's archetype reports every other required target that has none, so
> a repository with requirements and no test matrix is still told. An archetype
> that no loaded module declares is a misspelling or a missing module, not an
> empty population, so it is reported on every corpus.
>
> **Not gated on `minted_anything` — and since CR-135 neither is
> `archetype-matches-nothing`.** A model-wide gate suppresses one declaration's
> finding because a *different* declaration succeeded, which is exactly
> `agent-ix/identity`: its FR criteria mint normally while 606 TC ids strand.
> The gate was written because a model legitimately declares archetypes an
> individual repository has no instance of; measured across 245 repositories,
> that reasoning cost the `test-case` signal in 57 of them to spare noise in
> the rest, and the noise is itself a declaration-side fact
> (`agent-ix/spec-artifacts-process#75`) rather than an engine one.
>
> **The section message names the column it could not check.** The wrong
> heading strands the table before the `id_column` is read, so on a document
> carrying both faults the column fault is *unobservable*. A reader told only
> about the heading fixes it, re-runs, and meets a second fault that was there
> all along. Naming the unchecked column is what makes that one pass instead of
> two.

> **CR-118 note (2026-08-24):** AC-34 is new — one heading name reached one
> heading. `agent-ix/quire-rs#272`; epic `agent-ix/quire-rs#264`.
>
> `TraceTarget.section` was `String`. A matrix that groups its rows under
> several headings minted only the group under the one declared name, so the
> denominator silently became *the rows under one heading* rather than *the
> rows this document declares* — and a repository in that state reports
> flawless minting health over the fraction it can see.
>
> **A pattern, not a list of names, and the reason is measured.** **[RAN]**
> over the 393 `type: TestMatrix` documents in `~/dev`: 434 test-case ids sit
> in a `Test ID` table the ecosystem's `test-case` target cannot reach, and
> **306 of them are under a heading that CONTAINS `Test Case Summary`** —
> `Test Case Summary (plugin scope)`, `Phase 4 Test Case Summary`,
> `Test Case Summary — packages/elements`. Those qualifiers are per-repository
> and per-phase, so the enumeration `#272` sketched
> (`["Test Case Summary", "Test Cases", "Integration Test Matrix"]`) reaches 14
> of the 434 and goes stale the day somebody writes `Phase 5`. The sequence
> form is kept because a differently-named table is a different claim and reads
> better as a name.
>
> **One key, and `*` is the only metacharacter.** A second `sections:` key
> would be two spellings of one thing under `deny_unknown_fields`, and every
> reader would have to handle both.
>
> A *glob* would make `?`, `[`, `]`, `{` and `}` special. Measured: **21**
> distinct `section:` values are declared across every `manifest.yaml` under
> `~/dev` and **none carries a glob metacharacter**, and of the 2,802 headings
> in 417 `type: TestMatrix` documents exactly **one** carries `[`/`]` (a
> markdown link) while `?`, `{`, `}` and `*` appear in none. So globset would
> not change the meaning of any declaration that exists today — this is a
> hazard the design forecloses, not one it was observed to hit, and it is
> claimed as no more than that.
>
> An earlier draft of this note cited `Edge Cases [deferred]` as a real
> ecosystem heading. **It is not.** It appears nowhere in `~/dev` and was
> invented to support the conclusion. The conclusion survives on the census
> above; the example did not exist.
>
> A name carrying no `*` is the heading exactly, which is what makes "a target
> declaring one section does not start matching others" a property of the
> design rather than a test.
>
> **The reference declaration widens with the target.** `traces-to` reads
> `Traces To` off the rows `test-case` mints. A section the target reaches and
> the reference does not is a row whose id exists and whose stated coverage
> nothing reads, so the criteria it answers for report unreferenced while the
> matrix looks healthy. Both take `SectionNames`; so does an obligation
> source's, which scans the same declared tables.
>
> **The realised delta is 42× smaller than the estimate, and the reason is the
> id column.** `#272` predicted Δtotal ≈ +3,514 rows and Δbacked ≈ +455, from
> CR-117's census of ids stranded by an absent section. **[RAN]** over the 241
> repositories `scripts/corpus.py` enumerates, before and after, with the same
> binary and only the declaration changed: **total 19,938 → 20,021 (+83)** and
> **backed 5,036 → 5,037 (+1)**, moving row backing 25.26% → 25.16%. Two
> repositories moved; a third, `filament-ide`, holds 221 more but is
> `SUPERSEDED` and correctly outside the population.
>
> The estimate counted ids whose section is absent. Minting one needs the
> declared `id_column` too, and the ecosystem's stranded rows overwhelmingly
> fail on **both**: 5,732 ids across 120 repositories sit under a non-declared
> heading in a table whose id column is `Test Case ID`, `Test Case` or `ID`.
> `agent-ix/identity` — the ticket's own 606-id example — was measured with
> `section: "*"`, matching every heading in the document: it mints **zero**
> test-case ids and reports 33 `id-column-matches-nothing` findings instead.
> Not one of its ~30 headings carries a `Test ID` column, so no widening of
> `section:` can reach a single one of those ids. That is precisely the second
> pass CR-117's message was written to warn about, now walked and counted; the
> remaining population is an `id_column` ticket, not this one.

> **CR-101 note (2026-08-22):** AC-31 is new — the overfit check.
> `agent-ix/quire-rs#237`; epic `agent-ix/quoin#197`.
>
> An improvement tuned against `filament-ide-rs` might be an improvement to the
> **engine**, or an improvement to `filament-ide-rs`. One corpus cannot tell
> those apart, and the whole metric-integrity programme would be worth little
> if its gains turned out to be one repository's.
>
> **A distribution, not an average.** The statistic that answers the question is
> *concentration*: what fraction of the total gain came from a single
> repository. A change lifting four repositories by five rows each and a change
> lifting one by twenty produce the same ecosystem total and mean opposite
> things. The script reports the number and names the repository; it does not
> pass or fail on it, because whether concentration is overfitting depends on
> what changed and a script cannot know that.
>
> **Gains and regressions are never netted.** A change that lifts most
> repositories while breaking one is a different fact from one that lifts them
> all, and a single signed total erases it.
>
> **A moving population is reported.** A sweep that silently shrank its own
> population would show every remaining repository improving — so the
> comparison is over the intersection and says how many entries dropped or
> appeared.
>
> **Unreadable is not zero.** A repository the engine could not read is recorded
> as unreadable, for the reason this entire programme exists: scored as 0 it is
> indistinguishable from a repository with nothing in it.
>
> `workflow_dispatch` only. 241 repositories is minutes of work, and a gate that
> runs on every push is a gate somebody disables.

> **CR-099 note (2026-08-22):** AC-30 is new — the corpus benchmark.
> `agent-ix/quire-rs#231`, implementing the engine half of `agent-ix/quoin`
> FR-043; epic `agent-ix/quoin#197`.

> **STD-228 implementation note (2026-10-21):** `make bench` and
> `make bench-update` use the Rust `quire-bench` tool. The governed measurement
> exporter also uses this Rust tool.
> A corpus input declaring `require_clean` is scored only from a clean
> checkout (FR-050-AC-52); the tier says how an entry is used.
>
> `coverage_baseline`'s byte-diff pattern extended from one fixture to the whole
> corpus. It **extends** the existing sweep tooling rather than replacing it:
> `sweep_coverage.py` and `ac_corpus_sweep.py` still do the walking; what is new
> is the pinned manifest, the score report and the ratchet.
>
> **Ratchet, not threshold.** A hand-picked threshold invites the number to be
> tuned to it — which is how `ac:unclassifiable` came to pass 99.2% of corpus
> cells (CR-019). A baseline moves only through `make bench-update`, whose diff
> belongs in the pull request.
>
> **Three refusals, and each is the point.** A corpus entry that cannot be read
> is skipped loudly; a metric the payload cannot supply is omitted **with its
> reason**; a run that can score nothing at all exits non-zero. Scoring any of
> those as `0` would reproduce the silent-zero defect *inside the thing built to
> catch it*.
>
> The two absences are distinguished, because they mean different things: a
> missing `binding_census` key means the engine predates FR-050-AC-27 and the
> score would be measuring the toolchain's **version**; an empty one means the
> corpus genuinely has no evidence symbols.
>
> **The sentinel does not depend on the code path it checks.** `hollow-denominator`
> is the engine's own report (FR-063-AC-5); the sentinel counts hollow metrics
> the engine did **not** flag, so a regression in that diagnostic cannot hide
> itself.
>
> **It caught two things on its first live run, both real.** The pinned tier-2
> corpus had moved — `filament-ide-rs` had moved off the adjudicated
> revision — and the corpus gate refused to score it rather than answering a
> different question with the same key. And the ratchet failed on `dead_tags`
> 0 → 1: a Python docstring in the benchmark's own test file opened with
> `FR-043-AC-9`, a **quoin** requirement id, which `python-docstring-id` bound
> as a quire-rs trace tag. The reference was reworded; the number is back to 0.

> **CR-098 note (2026-08-22):** AC-29 is new — the regression corpus is data.
> `agent-ix/quire-rs#232` and `agent-ix/quire-rs#233`, carrying
> `agent-ix/quire-rs#234`; epic `agent-ix/quoin#197`.
>
> `tests/fixtures/filament_core/graph_cases.json` — an 18-case
> `{name, tags, input, expect}` array behind one parameterized test — was the
> **only** data-driven scenario corpus in this repository. Everything else was
> hand-authored directory convention, which is why every new regression cost a
> new `.rs` file and why the six battletest failure families had nowhere to
> land.
>
> **`expect` asserts absence as well as presence.** `absent_diagnostic_reasons`
> is the half a fixture usually forgets, and it is the half that catches a check
> firing on healthy input — the failure mode that killed two diagnostics during
> CR-094 and that a presence-only corpus cannot express. The
> `marker-form-declared` case exists purely as the control for
> `marker-form-mismatch`: same tree, declared spelling, nothing fires.
>
> **`issue_ref` is required, not decorative** (`agent-ix/quire-rs#234`). A
> fixture whose origin is unrecorded becomes a fixture nobody dares change,
> which is how a corpus rots into a set of assertions everybody works around.
> `every_case_is_attributed_and_uniquely_named` enforces it.
>
> **Every field of `expect` is optional**, so a case asserts what it is about
> and stays silent on the rest. A corpus where each case pins the whole envelope
> fails forty cases on one unrelated change, and is then relaxed wholesale.
>
> **Directory corpora stay for what needs them.** A case here has no filesystem
> topology beyond the paths it lists, so anything about the walk, exclusion
> globs or symlinks still belongs in a real fixture tree. The claim is narrower:
> a scenario expressible as data should not cost a file.
>
> **Writing the six cases found no engine defect, and one fixture-authoring
> trap.** The first draft declared only an `acceptance-criterion` trace target,
> so a symbol binding `TC-001` left `backed` at 0 while `unbacked_rows` was
> empty — which reads as an inconsistency and is not one: `totals` counts minted
> **targets** bound, `unbacked_rows` counts **reference rows** unsatisfied, and
> a row is satisfied by its own id or any it references. The fixture module now
> declares both targets, as the real ISO module does.

> **CR-095 note (2026-08-22):** AC-28 is new — the catch-all is split out of the
> headline. `agent-ix/quire-rs#230`, epic `agent-ix/quoin#197`.
>
> `quire properties` headlined a large "criteria extractable" percentage over
> `agent-ix/filament-ide-rs`, and **most of the extractable criteria were the
> `universal` catch-all.** Excluding it, the specifically shaped set was a small
> fraction.
>
> Both numbers are true. The headline reads as *"half this specification is
> property-testable"*, and the specifically shaped fraction is the honest figure for *"the classifier said
> what property to write"* — and only the first is what a reader takes from a
> summary line and repeats. The fix is one clause, and it is worth an AC
> because the misreading is what the line invites.
>
> **What the split is, and is not.** Three shapes are excluded and for three
> different reasons: `universal` is the catch-all and adds nothing beyond
> `extractable` itself, `example` is `not-extractable` by construction, and
> `unclassified` means no signal fired. **This is not a quality ranking and must
> not become a gate** — a `universal` criterion is very often the right thing to
> write. It is a *reading-list* distinction: the specifically-shaped criteria are
> a tractable set to sit down with, and `idempotence` on an
> `FR-029-AC-1` pointed straight at a property worth writing.
>
> **Grounding is reported per shape because the two halves were disjoint in the
> wrong direction.** A classification record carries a shape *and* a
> decomposition (`domain` / `precondition` / `oracle`), and on that
> corpus nearly every specific-shape non-`example` record carried zero
> spans, while nearly every span-bearing record was `universal`. So the
> shapes that told a reader the most arrived with nothing a generator could be
> driven from, and the catch-all arrived with the decomposition. Per-shape rates
> make that readable from the payload instead of from a bespoke sweep.
>
> **Deliberately not a widening of the classifier.** `agent-ix/quire-rs#45`
> settled 31.3% recall at 93.3% precision as a measured ceiling and closed it as
> answered; nothing here trades that away. The remaining half of
> `agent-ix/quire-rs#228` — *why* a plainer `SHALL` clause defeats the span
> extractor when a `universal` one does not — stays open as its own question.

> **CR-093 note (2026-08-22):** AC-27 is new — the report states the premise its
> percentage rests on. `agent-ix/quire-rs#227`, epic `agent-ix/quoin#197`.
>
> `quire coverage` printed `555/2389 rows backed (23%)` over
> `agent-ix/filament-ide-rs` while its declared tag patterns matched **0 of
> 1,292** Rust evidence symbols. Correct arithmetic, meaningless number, and no
> signal anywhere in the payload that the traceability model could read the
> repository at all. A census that cannot say *"I may be measuring less than you
> think"* invites exactly the three SpecReviews (SR-150/151/152) that cited it.
>
> **Unconditional, and that breaks this FR's own convention on purpose.** Every
> other list here is skipped when empty so a conformant repository's payload
> stays byte-identical to a pre-field engine's — `no_symbol_rows`,
> `undeclared_statuses`, `shared_trace_ids`, `excluded_source_files` all do it.
> Those are defect lists: empty means nothing to say. This one is not a defect
> list. `1,292 candidates, 1,290 bound` is a reassurance no previous version of
> this payload could give, and a premise that only appears when it fails is one
> a reader cannot lean on when it holds. So `binding_census` is present for
> every repository with source symbols, and the checked-in FR-050-AC-20 baseline
> was regenerated to match — the diff is the census block and nothing else.
> FR-050-AC-7 is untouched: the guarantee there is that repeated runs agree, and
> they do.
>
> **CR-135 note (2026-08-26):** MP-201 now owns the 5% observation definition
> (`coverage.binding-read-v1`). FND-201 found that the old message crossed from
> observation into diagnosis by calling a marker-form mismatch the likeliest
> explanation without comparative evidence. The engine retains the factual
> boundary and both counts, but now says it cannot distinguish sparse tagging
> from a marker-form mismatch and tells the reader what to inspect. The plan is
> at `observe`; the boundary is neither a target nor a gate (`quire-rs#275`).
>
> **Two reasons, not one threshold.** `no-symbol-bound` is unambiguous — every
> candidate walked, every declared pattern missed — and needs no judgement.
> `low-symbol-binding` exists because at 3% a tail of genuinely untagged tests
> and a near-miss pattern look identical from inside the engine, so it reports
> both counts and names the forms rather than asserting which. The observation boundary is
> **5%**, and it is deliberately not a coverage target: an unbound candidate is
> usually a real untagged test, and a repository mid-migration sits well under
> any number worth calling healthy. Below it, the two explanations require
> inspection outside the engine.
>
> **Why the existing channel did not cover it.** `diagnostics` was already
> populated and read — 33 records on that corpus, all
> `uncatalogued-verification-method` — so the mechanism, the schema slot and the
> rendering all existed. There was simply no diagnostic class for "the extractor
> ran and matched nothing". And `untracked_symbols` is not this either: it
> reports symbols that bound to an id no row declares, i.e. symbols that
> *matched* a pattern. A symbol matching no pattern was invisible to every
> output surface.

> **CR-089 note (2026-08-21):** AC-26 is new — coverage records say which
> authored line they are about. `agent-ix/quire-rs#210`.
>
> No coverage record carried a line, so a consumer could not render
> `path:line: message` the way `validate` does, and an editor or agent could
> not jump to the offending matrix row — the blocker for the lint-shaped
> output in the companion `quire-cli` issue. The loss was two layers down:
> `parse_table` discarded line positions at parse, so `ScannedRow` had
> nothing to carry. Recovered without new parsing: `parse_table_with_lines`
> returns each row's content-relative line, and `rows_of` converts through
> `body_line_offset` + the section's `start_line` — the `to_doc_line`
> arithmetic, hand-verified against authored fixtures. Deliberately **not**
> `ears::abs_line`: measured against the real files, the grammar findings'
> line is one short for exactly this shape (`make validate` reports
> NFR-015's `effective` on line 20; it sits on 21) — a latent grammar-layer
> defect noted on #210 and out of its scope. `VerifiesRelation` now carries
> the symbol's declaration line, so `untracked_symbols` points at the tagged
> test. CR-086's dedup is preserved by comparing without `line`: two
> byte-identical duplicate rows still collapse to one record, which carries
> the first duplicate's line — letting the line distinguish them would have
> quietly reopened that decision. Contract: additive optional `line` on the
> five `$defs` (FR-055-CON-3), tc856 exercises them, TC-957 pins
> omitted-never-null in both directions, and the CR-057 byte-golden regen
> diff is the reviewed record of every recovered line. AC-24 and AC-25 are new — what `source_exclude`
> subtracts is observable, and an invalid glob is loud. `agent-ix/quire-rs#215`.
>
> CR-085 shipped the key verified safe as written, and the agreed direction was
> minimal prevention, maximal observability: a bad glob cannot be fully
> prevented, so it must be loud, not silent. Three silences remained. The walk
> bare-`continue`d on a match, so an over-broad glob silently dropped
> legitimate backing and the report read as a coverage regression
> indistinguishable from tests that were never written — AC-24 makes the
> subtraction a count on the report (`SymbolExtraction.excluded_source_files` →
> `SymbolGraph` → `CoverageReport`, skip-zero for AC-7 byte-identity; the
> human-rendered census line is `quire-cli`'s half and lands with its batch).
> `ExcludeSet::compile` dropped an uncompilable pattern and applied the rest —
> partial filtering with no diagnostic for any caller not routed through
> `TraceabilityModel::validate`, and `extract_tree_scoped` is `pub` over
> `&[String]` — AC-25 makes the compile seam a `Result` refusing the whole
> list as one unit, mirroring what validation does at load. And the load-time
> error for an invalid `source_exclude` read "invalid `exclude` pattern",
> with tc945's `contains("source_exclude")` satisfied by the location prefix
> alone; the message now names the key it checks and tc945 asserts the noun. AC-23 is new — one test-case id names one
> source symbol, and an id shared by several is a reported defect.
> `agent-ix/quire-rs#216`.
>
> The shipped crate held two instances — TC-943 tagged on two test
> fns (`src/symbols/typescript.rs`, CR-084) and TC-944 on two
> (`src/symbols/mod.rs`, CR-085) — and no surface reported either: the matrix
> lists each id once, the row is backed by *any* one of its binders, and so the
> row stays green while the other test rots or is deleted. The id has stopped
> naming which evidence backs the row.
>
> The policy decision #216 asked for: **1:1 for status-carrying row ids, not a
> declared N:1 convention.** The trace id is the join key between matrix row
> and evidence; an id that names a set cannot say which member satisfied it.
> The scoping is measured, not assumed: unscoped, the check fired on 100+ ids
> in this repository alone, overwhelmingly acceptance-criterion ids that are
> N:1 **by design** (TC-941 and TC-942 both bind FR-050-AC-21) — a rule
> misreading correct data. Scoped to ids whose rows carry a status — the rows
> whose green can rot — it reports 51 ids here, sampled 10/10 real: all are
> the older several-fns-per-row authoring convention (facet splits like
> TC-609 ×6, cross-surface parity like TC-528 bound from Rust and Python).
> Those 51 stay visible as advisory corpus debt; unification on 1:1 is
> enforcement work gated on its own measurement, per the promotion rule.
> Advisory-first, as CR-083 did it: a report list that does not affect
> `totals` and is not gated by `--strict` in this revision. The two shipped
> instances are re-idded in the same change (TC-948, TC-949) and no longer
> appear in the list.

> **CR-085 note (2026-08-20):** AC-22 is new — a declared `source_exclude:`
> scopes the **source-symbol walk**. `agent-ix/quire-rs#199`.
>
> `quire coverage` walked the code tree with exactly one exclusion, the document
> root, and that exclusion is the caller's argument rather than anything a module
> can say. So a repository whose fixtures deliberately contain trace tags
> reported them as untracked symbols forever. This crate is the case in hand:
> `tests/fixtures/coverage_baseline/scope/src/lib.rs` carries `#[trace("TC-999")]`
> on a test that nothing declares, because *being unbacked is what it tests*. The
> fixture cannot change, so nothing on the authoring side could fix it.
>
> **A new key, not a widening of `exclude`, and the reason is measurable.**
> Every existing `exclude:` — model-level and per-declaration alike — is applied
> to a **document** path; none has ever been shown a source file. Meanwhile
> `spec-artifacts-process` FR-004-AC-9 *requires* every trace target to exclude
> `tests/**`, and **194 of this crate's ~458 `#[trace(` markers live under
> `tests/`** — a share that is near total in every Python and TypeScript
> repository in the ecosystem. A single key meaning both would delete the
> evidence tree and read as a catastrophic coverage regression. `tests/**` must
> therefore never appear on `source_exclude`; the declared value anchors at the
> fixture directory (`tests/fixtures/**`), and `globset` anchors a pattern at the
> start unless it opens with `**/`, so it cannot reach `src/tests/fixtures/`.
>
> **This does not violate CR-045.** That note forbids *relocating* the two roots:
> "`spec/` is convention, not configuration: no manifest key and no flag
> relocates it." `source_exclude` subtracts *within* the code root and can do
> nothing else. Both roots still derive from one `--scope`, neither is nameable,
> and the document root's exclusion remains the caller's non-configurable
> argument — the globs are a second filter applied after it. TC-944 asserts the
> one-way property directly: declaring `spec/**` as a source glob neither
> un-excludes the document root nor admits anything under it.
>
> Applied **per file, after `language_of`**, never as a directory prune:
> `tests/fixtures/**` does not match the directory `tests/fixtures` itself, so
> glob pruning in `filter_entry` would be unreliable in precisely the case the
> key exists for. The `ExcludeSet` is compiled once outside the walk, for the
> reason CR-060 gave it its own type.
>
> **Scope, measured rather than quoted.** #199 says #198 "took the other 14",
> leaving `TC-999` as the last untracked symbol. That was stale on arrival:
> measured on the pinned engine, repo-root self-coverage reports **1** untracked
> symbol, not 4 — #198 landed and had already removed three `concat!`-fixture
> cases. So this change takes quire-rs from 1 to **0**. The three the earlier
> count included are trace-shaped ids inside string fixtures in real `src/`
> files, which no path glob can reach; they are not this ticket's.
>
> `spec/reviews/SR-048-wave-b-gap-analysis.md` triages `TC-999` as a permanent
> finding. It stops being reported from a repo-root scope once a module declares
> the glob, so that triage line is superseded and now says so.

> **CR-083 note (2026-08-20):** A status value the model's vocabulary classes as
> nothing is reported as its own defect (AC-21). `agent-ix/quire-rs#192`.
>
> `StatusClass::Unknown` has existed since the class was introduced and was
> computed and discarded on every run: the only consumer asked
> `class_of(value) == Complete`, `Unknown` compared false, and the row fell out
> of the report. A value the module's structural contract **admits** and its
> traceability model **does not class** was therefore exempt from the status-lie
> check by construction — not because the row was honest, but because the engine
> had an opinion, formed it, and threw it away.
>
> This is not hypothetical, and CR-015 already predicted it: it recorded the
> matrix vocabularies as "declared in two places … and drifting". Measured on
> `~/dev` today, over rows in the one locator that declares
> `column_patterns.Status`: **20 rows across 5 repositories** carry a status the
> model classes as nothing — 18 `⚠️` and 2 `🟡`. `spec-artifacts-process` admits
> `⚠️` at `manifest.yaml:261` and declares no class for it at `:825`; `🟡` is
> admitted by neither and fails validation already.
>
> **Placement is the substance of this change.** The classification runs *above*
> the `is_backed` early-continue, alongside the row's `document`. Vocabulary
> drift is a property of the declaration, not of the row's evidence, so a check
> that only ever saw unbacked rows would report a subset and read as complete.
> TC-942 is that assertion: a backed row with an undeclared status is reported,
> and it is the test that fails if the block is ever moved back down.
>
> **`--strict` deliberately does not gate on this list, in this release.** At the
> moment it ships, repositories across the ecosystem would flip red on an engine
> bump for a condition none of them has been told about yet. Promotion is a
> separate, measured, user-gated decision once the corpus is clean — the same
> advisory-first sequence FR-042 used. A gate is deferred here, never lowered.
>
> The record carries the authored string verbatim and **no class**: having none
> is the entire finding, and two undeclared glyphs in one corpus are
> distinguishable only by the value. `StatusClass` is not serialized.
>
> **CR-062 note (2026-08-17):** AC-15 and AC-19 are narrowed: the `document:`
> origin is **deleted**, and `archetype:` is the single required origin for a
> trace target and a document reference alike. `agent-ix/quire-rs#74`.
>
> The form existed for one reason, recorded verbatim in `traceability.rs` at the
> time: "`spec/tests.md` is on `DEFAULT_SKIP`, so archetype binding alone cannot
> see the file 184 repos call their Test Matrix." Type-driven corpus membership
> (#73) deleted that premise. Two ways to acquire a minting document
> then bought nothing and cost coverage, because path binding **enumerates**:
> the module declared three near-identical targets, one per filename the
> ecosystem happens to use (`spec/tests.md`, `spec/matrix.md`, `spec/evals.md`),
> and reached nothing nested. A correctly authored matrix at
> `spec/<module>/matrix/tests.md` minted zero ids.
>
> A corpus sweep (`scripts/sweep_coverage.py`, agent-ix/quire-rs#78), with this
> change plus the matching `spec-artifacts-process` collapse, shows dead trace
> tags falling. The whole change is one repository — `filament-ide-rs` — because
> it is the only repository in the ecosystem authoring nested module matrices. It is also the shape the ecosystem is moving
> toward, which is what makes enumeration the wrong contract rather than merely
> an inelegant one.
>
> Collapsing the *references* matters as much as the target: rebinding
> `test-case` alone leaves 49 dead tags in that repo, because `traces-to` and
> `functional-coverage` were path-bound too and could not read the nested
> matrices they describe. Nine declarations become three.
>
> Three consequences, each deliberate:
>
> 1. **`exclude:` is now load-bearing, not optional.** Archetype binding is what
>    lets a fixture matrix mint phantom ids — a fixture that exercises the
>    `TestMatrix` contract legitimately *is* `type: TestMatrix`. This is the
>    concern that kept path binding alive through CR-038 (67 phantom ids out of
>    `tests/fixtures/testmatrix/*.md`, 50 of them reported "backed"), and it is
>    answered by exclusion rather than by enumeration.
> 2. **A minting document that cannot be read is now reported *better*.** The
>    off-corpus reader returned `None` and emitted nothing until CR-054; the walk
>    emits `DocumentUnreadable` / `MissingUuid`. So AC-19's
>    `unreadable-declared-document` and `absent-declared-document` reasons are
>    withdrawn — CR-059 shipped them for a code path this change
>    deletes, which was the right call for the interim and is dead now.
>    (PLAT-2550: the walk did emit it, but the report did not pass it on.
>    FR-050-AC-80 does.)
>    `archetype-matches-nothing` is the surviving reason, and a misspelled
>    archetype is the surviving shape of the same fault.
> 3. **A mistyped matrix now mints nothing.** Under path binding, frontmatter was
>    irrelevant to minting. Measured before landing: 14 of 184 ecosystem matrices
>    were untyped or mistyped, **6 of them real matrices** carrying a Test Case
>    Summary (agent-ix/quire-rs#75). Left alone, this change would have taken
>    repositories minting zero test-case ids from 154 to 159. All six were
>    corrected first, and the measurement re-run: **153**. Zero matrices in the
>    ecosystem are frontmatter-less, which is the case that could have gone
>    silently invisible, and it is empty.
>
> **CR-060 note (2026-08-16):** AC-13 and AC-15 gain a **model-level**
> `exclude:`. CR-038 put `exclude:` on trace targets and document references,
> and `declared_tables::scan` applies it. The CR-028 criteria counts walk the
> corpus on their own axis — frontmatter `type` → archetype → grammar binding —
> and had no exclusion to apply at all, because criteria classification is not
> a declared target and there was nothing to hang one on.
>
> So a document under a declared-excluded path still contributed to
> `CoverageReport.criteria` and to `totals.criteria` / `totals.property_shaped`.
> Deliberately malformed fixture data inflated the criteria denominator, and its
> body was parsed during coverage despite the declaration saying it is not
> corpus data — the same class CR-038 fixed for trace targets, where scanning
> `spec-artifacts-process` by archetype minted 67 test-case ids out of
> `tests/fixtures/testmatrix/*.md`.
>
> The fix is not to union the declared excludes into the criteria walk. That
> couples two axes CR-028 kept orthogonal, and it silently promotes a
> per-declaration statement — "these documents mint no ids *for me*" — into a
> global one. **Which paths hold test data is a property of the repository**, so
> it is declared once, at the model: `traceability.exclude`. Both the criteria
> walk and every declaration read it, and a per-declaration `exclude:` keeps its
> narrower meaning unchanged.
>
> It scopes **traceability only**, and the AC says so rather than saying "not
> corpus data", which would promise more than it delivers. An excluded document
> is still a document: `validate_bundle` schema- and grammar-checks it like any
> other. Being outside the coverage rollup is not a licence to be malformed in
> ways nobody reports — and a deliberately malformed fixture is usually
> malformed in exactly one axis on purpose.
>
> Consequences worth stating. It merges across modules as a **union**, not
> first-wins like every named entry: a path one module calls non-corpus must not
> become corpus because another loaded first, and the set does not depend on
> load order (NFR-006). It does not make a model *declared* — a module saying
> only "these paths are not corpus data" has declared nothing to reconcile
> against. And the globs are now compiled **once** per model rather than per
> pattern per question, because the criteria walk asks about every document in
> the corpus and a glob build per document would land on the NFR-015 walk.
>
> This changes the report for repositories that declare `exclude:` and have
> criteria under the excluded paths, so it is a deliberate, reviewable diff
> against the AC-20 baseline — whose companion test pinned this leak on purpose
> so that closing it could not be absorbed. Closes agent-ix/quire-rs#124.

> **CR-059 note (2026-08-16):** AC-19 is amended: an **absent** declared
> document and a **present but unreadable** one are no longer the same finding.
> CR-054 made a declared `document:` that fails to open a reported diagnostic
> instead of a swallowed `.ok()?`, and flattened `io::Error` to a string at the
> point of the read — so `NotFound` became indistinguishable from permission
> denied, an IO error, or a directory where a file was expected.
>
> Running the engine against this repository produced several
> such diagnostics, all of one shape — `spec/evals.md` and `spec/matrix.md`,
> named by three declarations each. `spec-artifacts-process` declares those two
> auxiliary sources, this repository's matrix is `spec/tests.md`, and it has
> neither. The declarations are **optional by convention**: a module shipped
> across the whole ecosystem names the auxiliary documents any of them *might*
> have. So the diagnostic was technically true and practically noise, and it
> would have fired on most repositories on that module the moment they upgraded.
> This is the finding that made SR-007 CONDITIONAL rather than PASS.
>
> The two failures are different facts. `NotFound` over an optional fleet-wide
> declaration is the **ordinary** case, and it gets the rule
> `archetype-matches-nothing` already uses and for the same reason — reported
> only when the model minted nothing at all, which is the shape a typo in the
> one document that mattered produces. Anything else is **always** wrong: the
> file is there and the ids vanished anyway, which is precisely the CR-045
> silent-un-minting class CR-054 was filed about, and it is reported either way.
>
> Two machine reasons, not one: `unreadable-declared-document` keeps its
> meaning narrowed to the always-wrong case, and `absent-declared-document` is
> new. Both consumers read the one `scan_reason` vocabulary, so `quire validate`
> cannot drift from `quire coverage` — the property CR-054 established, now
> asserted on the validate side too, which had no test at all.
>
> This changes the report for repositories that declare absent auxiliary
> documents, so it is a deliberate, reviewable diff against the AC-20 baseline.
> Which is what that baseline is for. Closes agent-ix/quire-rs#129.

> **CR-049 note (2026-08-15):** The *Declaration-driven body selection*
> section and AC-18 are new. The model was always a projection the engine
> discarded — `reconcile` reads one named section of one named archetype,
> one named column per trace target, and was handed a full parse of every
> markdown file in the tree. With the header/body split (CR-046) and the
> lazy body tier (CR-047), the selection the model declares now bounds what
> is parsed: `declared_tables::scan` and `criteria_counts` decide on the
> header tier (frontmatter `type`, then the archetype's grammar binding)
> and only then touch `body()`. This changes what is *parsed*, never what
> is *reconciled* — byte-identity of the report (AC-7) is the whole gate.
> `quire properties` remains glob-driven and builds no corpus; if it grows
> a corpus-driven mode, its selection is "archetypes with a grammar
> binding", the same read `criteria_counts` uses
> (agent-ix/quire-rs#94, umbrella #90).

> **CR-045 note (2026-08-15):** The *Two roots, one scope* section and AC-17
> are new, and the phantom `[--source <DIR>]...` flag is withdrawn from the
> invocation line — it was specified but never implemented, and the decided
> design derives both roots from the one `--scope` instead of adding a second
> flag (umbrella agent-ix/quire-rs#90: `spec/` is convention, not
> configuration). Before this note, `quire coverage` handed `--scope` to both
> `Spec::from_path` and the symbol extractor, so the corpus walk read the
> whole repository — see the CR-045 note in
> [FR-024](./FR-024-parallel-repo-walk.md) for the measured blast radius.
> `--scope` stays the report's relativization base; only what is *traversed*
> changes, never what is *reconciled* (AC-7 byte-identity is the gate).

> **CR-041 note (2026-08-14):** A status lie is a row claiming evidence it does
> not have. Some rows cannot have that evidence *by their own declared method*:
> an agent-behaviour eval is verified by running an agent against a live
> scenario, an inspection by a person reading code. Neither produces a symbol a
> trace tag could attach to, so reporting them as lies asserts something the
> declared method makes impossible.
>
> Measured in `quoin`, where it bites hardest: of 55 status lies, **40 are
> agent-behaviour evals** whose answerable ids are an eval id and a user-story
> id — neither of which any source symbol can ever back (agent-ix/quoin#65).
> quire-rs's own matrix has exactly one such row, which is why the gap was
> invisible from here.
>
> AC-16 adds `vocabularies.no_source_symbol` plus the `test_type_column` it is
> read from. Which methods produce code stays **module-declared**: the engine
> knowing that "Eval" or "Inspection" is special would be the hardcoded
> semantics FR-050 exists to avoid. The exemption changes the **verdict and
> never the facts** — an exempted row stays in `unbacked_rows` and the
> backed/total counts are untouched; only the lie is withdrawn, and a
> `no_symbol_rows` entry says which declared value withdrew it.
>
> `no_symbol_rows` is absent-by-default and skipped when empty, so a module
> declaring no such vocabulary serializes byte-identically to one written before
> the field existed (FR-050-AC-7). Declaring a value outside the `test_type`
> vocabulary, or omitting `test_type_column`, fails module load — a typo there
> would silently exempt nothing, which is the failure mode this whole programme
> keeps finding.

> **CR-038 note (2026-08-13):** A trace target had no way to say which paths it
> covers, and `archetype` + `document` was rejected as an incoherent pair. Both
> limits fall out of the same fact: `spec/tests.md` is on the corpus walk's
> `DEFAULT_SKIP`, so `archetype: TestMatrix` cannot see the file 184 repos call
> their Test Matrix, while every matrix that is *not* named `tests.md` — test
> fixtures included — is in the corpus and mints ids.
>
> Measured cost of having neither: scanning `spec-artifacts-process` by
> archetype minted 67 test-case ids from `tests/fixtures/testmatrix/*.md`, of
> which 50 read as **backed**, because a fixture reusing `TC-017` collides with
> the real one. A phantom backed row is precisely the falsehood this rollup
> exists to catch. The workaround that shipped instead binds by `document:`
> path — nine entries where two would do, one of them a filename that exists in
> a single repo and is dead weight in every other.
>
> AC-15 adds `exclude:` globs and allows the pair. Which paths hold test data
> stays **module-declared**: an engine that knew `tests/fixtures/` was special
> would be exactly the hardcoded semantics this model exists to avoid.
> `exclude` is absent-by-default and skipped on serialization, so a model that
> declares none is byte-identical to one written before the field existed
> (FR-050-AC-7).
>
> **Still open:** archetype binding remains blind to `tests.md` itself; naming
> it as the entry's `document` is what closes the gap. Whether the walk should
> stop skipping a file whose frontmatter names a registered archetype is a
> separate call with ecosystem-wide reach, tracked in agent-ix/quire-rs#63.
>
> **CR-035 note (2026-08-13):** FR-050-AC-9 covers *"no module declares a
> model"*. Nothing covered *"a model is declared and matched no rows"*, so the
> command had no reason to treat it as anything — and it treated it as success:
> `(backed * 100).checked_div(total).unwrap_or(100)` printed `0/0 rows backed
> (100%)`, and `--strict` fires only on non-empty `unbacked_rows` /
> `status_lies`, which are both empty when nothing matched. A gate wired to that
> command passed vacuously. It is how the ecosystem-wide failure in
> `spec-artifacts-process` (agent-ix/spec-artifacts-process#22) went unnoticed
> for nine days.
>
> The two states are opposites and must not render alike: `100%` on an empty
> denominator means "found nothing", not "all covered". AC-14 makes zero matched
> rows a distinct report line and a non-zero `--strict` exit.
>
> **Scope:** the fix is CLI-only. `CoverageReport` gains no field — a consumer
> reading `--json` already tests `totals.total == 0`, and a field carrying the
> same fact would be a second source for it. FR-050-AC-7's byte-identical
> guarantee is therefore untouched, which is the point of not adding one.
>
> **CR-028 note (2026-08-07):** `CoverageReport` grows a `criteria` field and
> `CoverageTotals` grows two counts — a criteria count and a property-shaped
> count — carrying the classification
> [FR-052](./FR-052-acceptance-criteria-property-classification.md) computes.
> The rollup gains a grammar dependency and **no acceptance-criteria knowledge**:
> it walks the already-path-sorted corpus, asks FR-052 for per-document counts,
> and skips any document yielding none, so a non-requirement corpus produces an
> empty list and output identical to today's. The counts are declaration-free by
> necessity — the process module declares exactly one trace target and no
> document references over criteria rows, so there is no group to hang a
> declared column on, and a declaration-driven column would ship structurally
> present and permanently unpopulated.
>
> The FR-050-AC-7 byte-identical guarantee therefore now covers content this FR
> does not otherwise describe. That is the point of stating it here rather than
> in FR-052: the ordering discipline is this FR's, the new fields sort into the
> same determinism block as every other, and `#[serde(default)]` on all three
> keeps a report written by an older engine round-tripping.
>
> FR-050-CON-1 is unaffected. A count is not a verdict, and a low
> property-shaped count is not a failing corpus — CR-020 already recorded that
> StR criteria legitimately score low. Judgment stays in the consuming workflow.

> **CR-015 note:** The ecosystem sweep behind FR-003 (report:
> `spec-artifacts-process/reports/2026-08-04-tests-md-sweep.md`) found the
> matrix vocabularies declared in two places — a module's `column_choices` and
> this model's status vocabulary — and drifting. It also found the authored
> corpus using forms the model could not express: statuses carrying the reason
> they are partial (`⚠️ scale evidence deferred`), a retired class, and
> `Traces To` cells written as ranges or carrying parenthetical qualifiers. This
> amendment makes the model the single source for column vocabularies, classes
> statuses by leading marker, and moves range expansion and annotation stripping
> into declared, default-off normalizations so the engine gains no behaviour a
> module has not asked for.

> **CR-200 note (2026-11-08, agent-ix/quire-rs#223, PLAT-321):** `make validate`
> is per-document structural validation, so a well-formed matrix whose coverage
> row declares `AC-1..N` but whose audit table lacks one criterion's row stayed
> green (the FR-051-AC-18 shape). AC-58 adds a completeness check over the
> audit table rather than a baseline count: a baseline would admit the drift it
> was taken at. The check is bidirectional so that a coverage range declaring an
> id no document defines, or an audit row mislabelled with another
> requirement's id, cannot return. Its tombstone vocabulary is fixed in the
> engine because the matrix archetype declares none; it is the document's own
> marker for a non-criterion, kept apart from the module-declared retirement of
> AC-55. The matrix and corpus were corrected where the check found real
> defects; the rule is not widened to fit them.
>
> **CR note (2026-11-12, PLAT-1501):** this repository's own `spec/tests.md` is
> deleted; the computed matrix (`quire matrix`) is its coverage record. The
> `make validate` audit-table stage and the `audit_table::audit_spec_dir`
> helper, which only read that one file, are removed. AC-58 keeps the
> `audit_gaps` check for any hand-written matrix a module still keeps.

> **CR-423 note (2026-11-22, PLAT-1793):** AC-69 is new. A repository ignore file could remove
> source from the symbol walk with nothing in the report; FR-051's Source walk (AC-55) now
> counts it, and this requirement owns the report member. The schema file
> (`schemas/output/coverage-v1.schema.json`, `additionalProperties: false`) must gain the
> member alongside the code; that is implementation work, not done in this spec-only change.

## Dependencies

- **Upstream**: [FR-051](./FR-051-source-symbol-extraction.md) (the symbol graph and trace tags), [FR-027](./FR-027-whole-spec-query-api.md) (corpus queries), [FR-014](./FR-014-module-activation.md) (manifest loading), [FR-010](./FR-010-query-api.md) (table extraction)
- **Upstream (added CR-028)**: [FR-052](./FR-052-acceptance-criteria-property-classification.md) (the per-criterion property classification the `criteria` counts summarize)
- **Downstream**: [FR-049](./FR-049-verification-reference-integrity.md) (reference declarations reused by bundle validation); `spec-artifacts-iso` declares the ISO model (follow-up change in that module); the `gap-analysis` workflow replaces its grep step with `quire coverage`; [FR-065](./FR-065-controlled-corpus-contract.md) (the controlled corpus whose cases assert against this payload — a case's `expect` is written against the shape published by FR-055)

> **CR-103 note (2026-08-22):** `agent-ix/quire-rs#237`, reopened.
> SR-054 FND-005 — **the ratchet's corpus was one language.**
>
> `bench/manifest.json` listed `self` and `filament-ide-rs`, both Rust, and the
> second is skipped whenever it sits off its pin. So the benchmark that exists
> to catch a check going wrong measured exactly one Rust repository, which is
> why CR-102's two false-positive classes reached a release: the TypeScript
> misread needed a TypeScript corpus to be visible, and the count-shaped
> hollow-denominator needed a repository where `coverage.implements` reads
> zero. Neither existed.
>
> **`quoin` (TypeScript) and `spec-artifacts-process` (Python) are now scored,
> and each is the corpus that exposed one of those defects.** They are working
> trees this repository does not control, so they carry a `metrics` allowlist
> and are scored on the two **gates** only. Ratcheting their `backed_pct` would
> move whenever somebody writes a spec row and train everyone to run
> `bench-update` reflexively, which is how a ratchet stops being one.
>
> **`skeptic.suspicion_rate` is the guard, and it was verified end to end** —
> not by reasoning about it. Reverting the CR-102 guard-list fix and re-running:
>
> ```
> !! quoin/skeptic.suspicion_rate: 99.1 (baseline 0.0) [percent of evidence symbols]
>      regressed against 0.0
> $ echo $?   # 1
> ```
>
> Restored, it reads `0.0` and the run is green. Current baselines: `quoin`
> 0.0, `spec-artifacts-process` 0.0, `self` 0.21 — the two genuine
> TC-1596-shaped positives in this crate's parser suite.
>
> **The determinism test was also rewritten.** SR-014 FND-003: it called a pure
> function twice and compared, which cannot fail short of deliberately
> injecting a clock. It now asserts the absence of any time-varying field on a
> scored row, which is the guard it was reaching for — verified by adding
> `generated_at` to a row and watching it fail.

> **CR-201 note (2026-11-08, PLAT-874):** AC-59 is the coverage half of FR-051-AC-29. A build that cannot read a language in the tree used to return a successful, plausible ~0%-backed report; coverage now refuses (`CoverageError::ExtractionUnavailable`). FR-051 owns the extraction fact, this FR owns the refusal to compute over it.

> **CR-411 note (2026-11-11, PLAT-1392):** AC-67 is new — row-aware binding
> constrained with no rows to bind against. #587 (PLAT-2) added every minted
> criterion id to the constrained set whether or not the repository declared
> any matrix row; quire-spec-language removed its hand-written TestMatrix files
> (#860, the matrix is computed), so every criterion tag was rejected as
> `criterion-tagged-outside-row` and `quire matrix` bound nothing. The
> constraint now exists only where test-matrix rows do, and inspection rows
> widen without constraining. A repository that does declare a matrix keeps
> PLAT-2's rule unchanged.

> **CR-PLAT-1767 note (2026-11-16):** PLAT-1767 arose from a reported mismatch
> between the row-aware behavior introduced by CR-411 and the `spec-matrix`
> workflow after repositories began relying on trace markers without
> hand-maintained Test Matrix rows. The report prompted a review of the
> criterion-backing contract.

> **CR-210 note (2026-11-08, PLAT-313):** AC-63 is new — one column name reached one column. `agent-ix/quire-rs#318`.
>
> `TraceTarget` `id_column` was a single string. A matrix whose tables spell the id column differently across sections (`Test ID` in one, `TC` in another) could mint only the spelling the target named, so the rest of the table was reported as stranded or went unminted. It takes the shape CR-118 gave `section:` — the same key, scalar or sequence, `*` the only metacharacter, exact otherwise — and reuses its semantics rather than defining a second matching rule.
>
> **Control.** A target declaring one column must not start reading others: a table also holding `ID` and `Test ID` columns mints only from the declared one. That is the half a widening quietly breaks.
>
> **Guidance, not a mandate: the bare `ID` column.** On a TestMatrix target, declaring the bare `ID` column is a design caution, because `ID` is also the acceptance-criterion id column of requirement documents and a TestMatrix table that carries it would mint criteria as test cases. The sequence form makes that declaration possible; it does not make it advisable. Declare the specific headers a target means. No validation is added to forbid it.
>
> **Non-goals.** No census of repositories, no pinned counts, and no before/after sweep gate belong to this requirement.

> **CR-425 note (2026-11-25, PLAT-1449):** AC-70 adds a sectionless target
> source for authored artifact ids already carried in frontmatter. A typed
> `TC` document's identity is its frontmatter `id`; requiring a duplicate
> table row would create a second, hand-kept identity and let the two drift.
> Existing section-based sources and their defaults are unchanged.

> **CR-PLAT-1963 note (2026-11-27, SWM-247 / SWM-248):** AC-71..74 add
> parented target groups, named-reference completeness warnings and typed
> table assertions. The engine `CoverageReport` serializes parent groups and
> the public `quire matrix` projection exposes them separately from the
> obligation-only `coverage_matrix`, so a rule with zero evaluations remains
> visible without changing the matrix's obligation population. Cross-table
> equality compares rows only within one source document; equal values across
> separate RoleSpec documents are independent. Duplicate ids fail validation;
> unused target ids and all-judgement parent groups remain diagnostic-only
> warnings. These declarations reuse the existing table scanner and are
> validated at module load; modules that omit them keep existing behavior.

> **CR-PLAT-1149 (2026-11-02):** A shared TC can bind one criterion while
> its sibling criteria have no claims. Reproduced on current main with the
> retained RT FR-008-AC-3/4/10/11/12 rows and partial TC-025 evidence.
> FR-050-AC-3 now uses the existing module-derived obligation identity
> (the native selected inventory in retained-evidence mode). Aggregate rows,
> accepted exact retained bindings, retirement and pending-status semantics
> keep their contracts. Attributed structural failure/control fixtures execute
> in Rust, Python and TypeScript; these are binding tests, not qualification
> of the RT behaviors. The earlier PLAT-1149 PR measured the same defect on
> FR-038-AC-131 at quire-contract-ir `2c6c9bd`.
