//! Scanning the tables a traceability model declares (FR-049 / FR-050).
//!
//! Both the reference-integrity check and the coverage rollup read the same
//! shape: "the table under section S of every document of archetype A". This is
//! that one scan, so the two consumers cannot drift apart on which rows they
//! see.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::spec::Spec;
use super::unread::{UnreadInput, UnreadReason};
use super::walk::LoadedDocument;
use crate::ast::{QuireDocument, QuireSection};
use crate::parser::outside_rows::{rows_outside_tables, TableLines};
use crate::query::LocatedTable;
use crate::registry::Registry;
use crate::traceability::{
    IdColumns, SectionNames, TraceTarget, TraceTargetSource, TraceabilityModel,
};
use ix_trace_rs::implements;

/// One scanned table row: the document it lives in, its cells keyed by the
/// table's own column headers (trimmed, as authored), and the 1-based document
/// line the row sits on (#210).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScannedRow {
    pub path: PathBuf,
    pub cells: BTreeMap<String, String>,
    /// The table's headers in column order; `cells` is keyed by them but does
    /// not keep their order.
    pub columns: Vec<String>,
    /// Ordinal of the matched section the row's table sits under, within its
    /// document (see [`tables_of_sections`]).
    pub section: usize,
    /// 1-based line of the row in its document, frontmatter included — the
    /// same numbering `validate` findings use, so a consumer can render
    /// `path:line:` and an editor can jump to the authored row.
    pub line: usize,
}

impl ScannedRow {
    /// The value of `column`, case-insensitively, when non-empty.
    pub fn cell(&self, column: &str) -> Option<&str> {
        self.cell_raw(column).filter(|v| !v.is_empty())
    }

    /// The value of `column`, case-insensitively, empty included: `Some("")`
    /// is a cell the row carries blank, `None` is a column it lacks.
    pub fn cell_raw(&self, column: &str) -> Option<&str> {
        self.cells
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(column))
            .map(|(_, value)| value.as_str())
    }

    /// The distinct non-empty ids held by every column `columns` selects, in
    /// column order (FR-050-AC-63). A row whose matched columns hold the same
    /// id yields it once.
    pub fn ids(&self, columns: &IdColumns) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for header in self.columns.iter().filter(|h| columns.matches(h)) {
            let Some(value) = self.cells.get(header).map(String::as_str) else {
                continue;
            };
            if !value.is_empty() && !out.contains(&value) {
                out.push(value);
            }
        }
        out
    }
}

/// What one declaration says about where its rows live: every bundle document
/// of an archetype, minus anything `exclude` matches (CR-038, CR-060).
///
/// Passed as a struct rather than positional arguments because the two
/// consumers construct it from two different declaration types.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DeclaredScope<'a> {
    /// The declaration's own name, so a diagnostic can say which one of them
    /// scanned nothing (CR-054).
    pub name: &'a str,
    pub archetype: &'a str,
    /// This declaration's own `exclude:` — "these documents mint no ids for
    /// *me*" (CR-038).
    pub exclude: &'a ExcludeSet,
    /// The model-level `exclude:` — "these paths hold no traceable data"
    /// (CR-060). Applied in addition to the declaration's own, never instead.
    pub model_exclude: &'a ExcludeSet,
    /// `Some(id_column)` when this scan is a **trace target** — a declaration
    /// that mints ids out of that column — and `None` when it merely reads an
    /// existing column (a document reference, an obligation source).
    ///
    /// One field rather than two, because both things the minting diagnostics
    /// need are the same fact: *this* declaration is where ids come from, and
    /// *that* column is where their identity is (CR-117, #270).
    ///
    /// The distinction is what keeps `section-matches-nothing` off healthy
    /// repositories. A reference declaration's section is legitimately
    /// optional — the ecosystem's `functional-coverage` reads `## Functional
    /// Requirement Coverage`, which the `spec-matrix` template emits only when
    /// there is something to put in it — so firing there would report a
    /// finding on every well-formed Test Matrix in the corpus. A trace
    /// required target's section is not optional: it is the whole of what the
    /// declaration selects the document for, and an archetype-matching
    /// document without it mints nothing. Optional targets may have no
    /// matching documents and may omit the section on selected documents.
    pub mints: Option<&'a IdColumns>,
    /// Explicit or model-default status column checked on a reference table
    /// exposing a status-shaped header. Tables with no status axis remain out of
    /// scope; a near-miss such as `Coverage Status` is no longer silent (#341).
    pub status_column: Option<crate::traceability::SelectedStatusColumn<'a>>,
    /// `(reference column, kind column)` of a kind-typed document reference:
    /// a table with the first header and not the second is reported per
    /// table, rows or no rows (FR-049-AC-18).
    pub kind_column: Option<(&'a str, &'a str)>,
    /// Whether absence of a matching archetype or minting section is itself a
    /// finding. This is independent of `mints`: an optional target still scans
    /// and validates a present section (#327).
    pub target_required: bool,
}

/// Compiled exclusion globs.
///
/// Compiled **once** rather than per call: `excludes` is asked about every
/// document of a declared archetype, and since CR-060 about every document in
/// the corpus for the criteria walk, so compiling each pattern per question
/// would put a glob build on the NFR-015 walk.
///
/// An empty set matches nothing, which is what an undeclared `exclude:` means.
#[derive(Debug, Default)]
pub(crate) struct ExcludeSet {
    set: Option<globset::GlobSet>,
}

impl ExcludeSet {
    /// Compile `patterns`, refusing the **whole list** on the first pattern
    /// that does not compile (#215). Until then an uncompilable pattern was
    /// silently dropped while the rest still applied — partial filtering with
    /// no diagnostic, for any caller not routed through
    /// [`TraceabilityModel::validate`](crate::traceability::TraceabilityModel::validate).
    /// All-or-nothing mirrors what validation does at module load: an invalid
    /// glob list never filters, it errors.
    ///
    /// The error names the offending pattern; the caller names the key it was
    /// authored under.
    pub(crate) fn compile(patterns: &[String]) -> Result<Self, String> {
        if patterns.is_empty() {
            return Ok(Self::default());
        }
        let mut builder = globset::GlobSetBuilder::new();
        for pattern in patterns {
            let glob = globset::Glob::new(pattern)
                .map_err(|e| format!("invalid glob pattern '{pattern}': {e}"))?;
            builder.add(glob);
        }
        let set = builder
            .build()
            .map_err(|e| format!("glob set does not build: {e}"))?;
        Ok(Self { set: Some(set) })
    }

    /// [`Self::compile`] for patterns that already passed
    /// `TraceabilityModel::validate` at module load (FR-050-AC-2), where an
    /// error is unreachable. A hand-built model that skipped validation fails
    /// the debug assertion in tests; in release it filters **nothing** — never
    /// partially — which the count/diagnostic surfaces of #215 make visible.
    pub(crate) fn compile_validated(patterns: &[String]) -> Self {
        match Self::compile(patterns) {
            Ok(set) => set,
            Err(reason) => {
                debug_assert!(
                    false,
                    "unvalidated exclude patterns reached compile: {reason}"
                );
                Self::default()
            }
        }
    }

    /// True when `relative` — a scope-relative, `/`-separated path — is
    /// excluded.
    ///
    /// `pub(crate)` since CR-085: the symbol walk has already normalized the
    /// relative path for its own identity, and going through [`excludes`] would
    /// make it build a `Path` and re-derive that string for every file.
    pub(crate) fn matches(&self, relative: &str) -> bool {
        self.set.as_ref().is_some_and(|set| set.is_match(relative))
    }

    /// True when the directory `relative` is excluded: by its own name, or
    /// because the globs match everything below it. `spec/vendor/**` does not
    /// match the name `spec/vendor`. `child` stands for any name that counts
    /// below the directory.
    pub(crate) fn matches_directory(&self, relative: &str, child: &str) -> bool {
        let below = match relative {
            "" | "." => String::new(),
            _ => format!("{relative}/"),
        };
        self.matches(relative)
            || [format!("{below}{child}"), format!("{below}~/{child}")]
                .iter()
                .all(|path| self.matches(path))
    }

    /// True when `path` is excluded, deriving the scope-relative form only
    /// when there is something to match it against.
    pub(crate) fn excludes(&self, root: &Path, path: &Path) -> bool {
        !self.is_empty() && self.matches(&relative_path(root, path))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.set.is_none()
    }
}

/// What a scan noticed about the **declaration**, as opposed to its rows
/// (CR-054). CR-049 made body selection load-bearing on the declaration, so a
/// declaration that selects nothing no longer merely reports nothing — it
/// stops the engine from parsing anything. Each of these is a scan that
/// produced no rows for a reason the operator can act on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
// The shared `MatchesNothing` postfix is the point, not an accident of naming:
// each variant is one-to-one with the machine reason token `scan_reason`
// returns, and those tokens — `archetype-matches-nothing`,
// `section-matches-nothing`, `id-column-matches-nothing` — are ecosystem
// vocabulary asserted by fixtures in `agent-ix/qa-corpus` and read by quoin.
// Renaming the variants to satisfy the lint would put the enum and the
// vocabulary one rename apart from disagreeing.
#[allow(clippy::enum_variant_names)]
pub(crate) enum ScanDiagnostic {
    /// The declared archetype names no document in the corpus.
    ///
    /// Reported **whenever it happens** (`agent-ix/quire-rs#304`, CR-135). It
    /// used to be suppressed as soon as any *other* declaration minted, on the
    /// reasoning that a model legitimately declares archetypes an individual
    /// repository has no instance of and reporting each would be noise. That
    /// reasoning is what made a repository with no TestMatrix indistinguishable
    /// from one whose TestMatrix is perfect: the target went missing from
    /// `groups` rather than appearing as zero, and no diagnostic mentioned it.
    ///
    /// Counted before `exclude` applies, so excluding every match is not
    /// reported as a missing archetype.
    ArchetypeMatchesNothing { archetype: String },

    /// The archetype selected the document and the declared **section** is not
    /// in it (CR-117, `agent-ix/quire-rs#270`).
    ///
    /// The dominant ecosystem failure, and until now the silent one: `rows_of`
    /// returned an empty `Vec` for a section it could not find, so a Test
    /// Matrix heading one word off produced the same payload as a matrix with
    /// no rows. A candidate census over 239 repositories counted **3,514 TC ids across 88
    /// repositories** mint nothing for this reason alone, and those repositories
    /// report 6.77% of rows backed against 32.55% for repositories whose
    /// heading matches.
    ///
    /// Reported **per document**, and never gated on whether the model minted
    /// something else. A repository whose FR criteria mint normally while its
    /// Test Matrix strands 606 ids is exactly the shape a model-wide gate hides
    /// (`agent-ix/quire-rs#304`).
    ///
    /// Carries `id_column` although it cannot check it: the wrong heading
    /// strands the table before the column is ever read, so a reader who fixes
    /// only the heading meets a second mismatch on the next run. The message
    /// names what it could NOT check, so that loop is walked once.
    SectionMatchesNothing {
        /// Scope-relative, `/`-separated — the form a report path and an
        /// `exclude` glob are both matched against (CR-038).
        document: String,
        archetype: String,
        /// EVERY section the declaration asked for, as authored (CR-118).
        /// A declaration may name several since #272, and "the declared
        /// section was not found" naming one of three is a message whose
        /// reader has to open the manifest to learn what the other two were.
        sections: Vec<String>,
        /// The headings the document actually has, in document order.
        headings: Vec<String>,
        /// The id column this scan could not reach; `None` for a target that
        /// mints from list items or headings and so has no column.
        id_columns: Option<Vec<String>>,
    },

    /// The section was found and the declared **id column** is not among the
    /// table's headers (CR-117, `agent-ix/quire-rs#270`).
    ///
    /// The near neighbour of [`Self::SectionMatchesNothing`], and it had to be
    /// its own token rather than one shared "matched nothing": the two produce
    /// payloads that agree in `totals`, `groups`, `diagnostics`,
    /// `binding_census`, `metrics` and `criteria`, and differ only in a
    /// `row_id: null` inside `unbacked_rows` — a field nobody reads off a
    /// coverage summary. Told only that *something* matched nothing, a reader of
    /// `agent-ix/identity` edits the heading, which is already correct, and
    /// leaves all 606 ids stranded.
    /// Every declared section the document has holds **no table**, so it mints
    /// nothing and no other diagnostic fires.
    ///
    /// A single section holding no table is ordinary — a parent heading whose
    /// rows live under deeper headings that are declared themselves — and
    /// reporting it would be noise on every nested matrix. It is a minting
    /// defect only when it is true of EVERY section the declaration matched, because then the document mints
    /// nothing and the two diagnostics that would have said so both stand
    /// down: `section-matches-nothing` needs no section to match, and
    /// `id-column-matches-nothing` needs a table to read headers from.
    ///
    /// Measured, and the reason this exists: widening the declared section in
    /// #272 made three repositories match a heading whose own content holds no
    /// table, so they LOST their `section-matches-nothing` while still minting
    /// zero — `filament-editor-app` went to a perfect 33/33
    /// `minting.section_hit_rate` with no minting diagnostic at all. That is
    /// the silent zero CR-117 landed one hour earlier to end, reintroduced by
    /// the fix after it.
    SectionHoldsNoTable {
        document: String,
        sections: Vec<String>,
        matched: Vec<String>,
    },
    IdColumnMatchesNothing {
        document: String,
        /// The heading of the section the table was actually found under —
        /// the matched one, not the declared pattern (CR-118). With several
        /// sections declared, "the table under `*Test Case Summary*`" names no
        /// table a reader can open.
        section: String,
        /// EVERY id column entry the declaration asked for (AC-63).
        id_columns: Vec<String>,
        /// The headers the table actually has, as authored.
        columns: Vec<String>,
    },
    /// A reference table exposes a status-shaped column, but not the column
    /// configured by the model-wide status vocabulary (#341).
    StatusColumnMatchesNothing {
        document: String,
        section: String,
        status_column: String,
        configuration_path: &'static str,
        columns: Vec<String>,
        line: usize,
    },
    /// A kind-typed reference table has the reference column but not the
    /// declared kind column (FR-049-AC-18).
    KindColumnMatchesNothing {
        document: String,
        section: String,
        reference_column: String,
        kind_column: String,
        columns: Vec<String>,
        line: usize,
    },
    /// A table without the id column, beside one that has it, holds an id of
    /// the document's own series that the target mints nowhere (FR-049-AC-34).
    IdOutsideIdColumn {
        document: String,
        id: String,
        id_columns: Vec<String>,
        columns: Vec<String>,
        line: usize,
    },
}

impl ScanDiagnostic {
    /// The scope-relative document this diagnostic is about, when it is about
    /// one (FR-050-AC-33 L2).
    ///
    /// `None` for [`Self::ArchetypeMatchesNothing`], which is a fault of the
    /// declaration rather than of any one document — there is no file to open.
    pub(crate) fn document(&self) -> Option<&str> {
        match self {
            Self::ArchetypeMatchesNothing { .. } => None,
            Self::SectionMatchesNothing { document, .. }
            | Self::SectionHoldsNoTable { document, .. }
            | Self::IdColumnMatchesNothing { document, .. }
            | Self::StatusColumnMatchesNothing { document, .. }
            | Self::KindColumnMatchesNothing { document, .. }
            | Self::IdOutsideIdColumn { document, .. } => Some(document),
        }
    }

    /// The smallest authored repair locus known for this selector failure.
    pub(crate) fn line(&self) -> Option<usize> {
        match self {
            Self::StatusColumnMatchesNothing { line, .. }
            | Self::KindColumnMatchesNothing { line, .. }
            | Self::IdOutsideIdColumn { line, .. } => Some(*line),
            _ => None,
        }
    }

    /// The one authored value the diagnostic is about, when there is one.
    pub(crate) fn value(&self) -> Option<&str> {
        match self {
            Self::IdOutsideIdColumn { id, .. } => Some(id),
            _ => None,
        }
    }
}

/// The diagnostics above, shared across every declaration in one
/// reconciliation.
///
/// Held a per-path harvest cache until CR-062: `harvest` re-read and re-parsed
/// the document a model named once per declaration. With binding by archetype
/// only, every minting document is a corpus document whose body is already
/// behind the FR-025 per-document once-cell, so the cache had nothing left to
/// cache.
#[derive(Debug, Default)]
pub(crate) struct ScanContext {
    diagnostics: Vec<(String, ScanDiagnostic)>,
    census: MintingCensus,
    /// The declaration and the document of each optional section that holds
    /// plain text and no criterion.
    prose: BTreeSet<(String, String)>,
}

/// What the minting scans were offered and what they could read
/// (`minting.section_hit_rate`, FR-063-AC-7).
///
/// Counted over **(trace target, document) pairs** rather than over distinct
/// documents. One archetype has one minting declaration in every ecosystem
/// module written so far, so the two coincide today; where they would not, the
/// pair is the honest unit — it is a declaration that failed to read a
/// document, and two declarations failing on one document are two failures to
/// fix.
///
/// Counted **after** `exclude:` applies, unlike the archetype count above: a
/// document the declaration deliberately excludes was never offered to it, so
/// scoring it as a miss would make every repository with a fixture tree look
/// like a repository with a wrong heading.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MintingCensus {
    /// (trace target, document) pairs the archetype selected and `exclude` kept.
    pub selected: usize,
    /// Of those, the pairs whose declared section was found.
    pub section_found: usize,
}

impl ScanContext {
    fn note(&mut self, declaration: &str, diagnostic: ScanDiagnostic) {
        let entry = (declaration.to_string(), diagnostic);
        if !self.diagnostics.contains(&entry) {
            self.diagnostics.push(entry);
        }
    }

    /// The documents whose criteria no minting scan could read: those a
    /// target that an `obligations:` source reads selected, whose required
    /// section, table or id column is missing. An optional section of plain
    /// text states no criterion that could be read, unless its heading is one
    /// below which another kind of document has to state them.
    #[implements("FR-050-AC-89", "FR-050-AC-93")]
    pub(crate) fn unread_criteria(&self, model: &TraceabilityModel) -> Vec<UnreadInput> {
        let states_criteria = |name: &str| {
            let mut sources = model.obligations.iter();
            sources.any(|source| source.target.as_deref() == Some(name))
        };
        let mut unread = BTreeMap::new();
        for (declaration, diagnostic) in &self.diagnostics {
            let (ScanDiagnostic::SectionMatchesNothing { document, .. }
            | ScanDiagnostic::SectionHoldsNoTable { document, .. }
            | ScanDiagnostic::IdColumnMatchesNothing { document, .. }) = diagnostic
            else {
                continue;
            };
            let is_prose = match diagnostic {
                ScanDiagnostic::SectionHoldsNoTable { matched, .. } => {
                    (self.prose).contains(&(declaration.clone(), document.clone()))
                        && !matched
                            .iter()
                            .any(|heading| promises_criteria(model, heading))
                }
                _ => false,
            };
            if states_criteria(declaration) && !is_prose {
                unread.entry(document).or_insert_with(|| UnreadInput {
                    path: document.clone(),
                    repo: None,
                    reason: UnreadReason::CriteriaNotRead,
                    message: format!(
                        "its criteria were not read: {} by declaration '{declaration}'",
                        scan_reason(diagnostic)
                    ),
                });
            }
        }
        unread.into_values().collect()
    }

    /// The minting census so far. Read before [`Self::into_diagnostics`]
    /// consumes the context.
    pub(crate) fn census(&self) -> MintingCensus {
        self.census
    }

    /// Drops the missing-archetype records when `spec` holds no document of
    /// any required trace target's archetype: such a corpus has no requirement
    /// or test document to be missing a population from. A record naming an
    /// archetype no module in `registry` declares is kept: that is a fault of
    /// the model, whatever the corpus holds.
    #[implements("FR-050-AC-19", "FR-050-AC-36")]
    pub(crate) fn drop_missing_archetypes_without_requirements(
        &mut self,
        spec: &Spec,
        model: &TraceabilityModel,
        registry: &Registry,
    ) {
        let holds_one = spec.documents().iter().any(|doc| {
            model
                .trace_targets
                .iter()
                .any(|target| target.required && doc.concept_type() == Some(&target.archetype))
        });
        if !holds_one {
            self.diagnostics.retain(|(_, diagnostic)| match diagnostic {
                ScanDiagnostic::ArchetypeMatchesNothing { archetype } => {
                    !registry.archetype_names().any(|name| name == archetype)
                }
                _ => true,
            });
        }
    }

    /// The declaration's diagnostics, sorted so the order is a property of the
    /// model rather than of the walk (NFR-006).
    ///
    /// **THE MODEL-WIDE GATE IS GONE** (`agent-ix/quire-rs#304`, CR-135). Until
    /// now this took a `minted_anything: bool` and, when the model had minted
    /// any id at all, dropped every [`ScanDiagnostic::ArchetypeMatchesNothing`]
    /// before returning. Its own doc comment already named the consequence: a
    /// model-wide *"did anything mint?"* switch suppresses one declaration's
    /// finding because a **different** declaration succeeded.
    ///
    /// So a repository with no TestMatrix at all reported `groups` containing
    /// only `acceptance-criterion` — the whole `test-case` target **missing
    /// from the payload rather than present and zero** — and said nothing about
    /// it, because the criteria declaration had minted. 47 repositories are in
    /// that state, and `agent-ix/identity` mints its FR criteria normally while
    /// stranding 606 TC ids.
    ///
    /// A missing denominator is not a low score, it is **no score**, and the two
    /// were indistinguishable on every surface this engine emits: a repository
    /// that never wrote a TestMatrix and one whose TestMatrix is perfect both
    /// reported nothing about `test-case`.
    ///
    /// The suppressed case the old gate was written for — a model declaring an
    /// archetype an individual repository has no instance of — is not noise
    /// either. It is the same fact, and it belongs in the payload where
    /// `agent-ix/quire-rs#277`'s gap census can size it. The census cannot size
    /// what the payload does not carry.
    ///
    /// A minting document that cannot be *read* is reported by the walk, as
    /// `DocumentUnreadable` / `MissingUuid` — an improvement over the
    /// `document:` form, whose reader returned `None` and said nothing.
    pub(crate) fn into_diagnostics(self) -> Vec<(String, ScanDiagnostic)> {
        let mut out = self.diagnostics;
        out.sort();
        out
    }
}

impl DeclaredScope<'_> {
    /// True when `path` is excluded from this declaration, by its own
    /// `exclude:` or by the model-level one (CR-060).
    ///
    /// Matching is on the **scope-relative** path, which is the only form a
    /// module can author against: an absolute path is a property of the
    /// machine, not of the repository.
    pub(crate) fn excludes(&self, root: &Path, path: &Path) -> bool {
        if self.exclude.is_empty() && self.model_exclude.is_empty() {
            return false;
        }
        let relative = relative_path(root, path);
        self.exclude.matches(&relative) || self.model_exclude.matches(&relative)
    }
}

/// Where the `obligations:` sources of a model read criteria.
pub(crate) struct CriteriaSources<'m> {
    /// Each archetype with the declared sections and what is excluded.
    sources: Vec<(&'m str, &'m SectionNames, ExcludeSet)>,
    exclude: ExcludeSet,
}

impl<'m> CriteriaSources<'m> {
    pub(crate) fn of(model: &'m TraceabilityModel) -> Self {
        let sources = model.obligations.iter().filter_map(|source| {
            let target = source.target.as_ref().and_then(|name| {
                let mut targets = model.trace_targets.iter();
                targets.find(|target| &target.name == name)
            });
            let (archetype, sections, exclude) = match target {
                Some(target) => (&target.archetype, target.section.as_ref()?, &target.exclude),
                None => (
                    source.archetype.as_ref()?,
                    source.section.as_ref()?,
                    &source.exclude,
                ),
            };
            let exclude = ExcludeSet::compile_validated(exclude);
            Some((archetype.as_str(), sections, exclude))
        });
        Self {
            sources: sources.collect(),
            exclude: ExcludeSet::compile_validated(&model.exclude),
        }
    }

    /// The declared sections that hold the criteria of `doc`; none for a
    /// document that states no requirement.
    pub(crate) fn sections_of(&self, root: &Path, doc: &LoadedDocument) -> Vec<&'m SectionNames> {
        if self.exclude.excludes(root, &doc.path) {
            return Vec::new();
        }
        self.sources
            .iter()
            .filter(|(archetype, _, exclude)| {
                doc.concept_type() == Some(*archetype) && !exclude.excludes(root, &doc.path)
            })
            .map(|(_, sections, _)| *sections)
            .collect()
    }
}

/// The requirement documents whose criteria tables are there and have no row.
/// Nothing is counted for such a requirement, so no count can show it.
#[implements("FR-050-AC-90")]
pub(crate) fn empty_criteria(
    spec: &Spec,
    root: &Path,
    model: &TraceabilityModel,
) -> Vec<UnreadInput> {
    let sources = CriteriaSources::of(model);
    let mut empty = Vec::new();
    for doc in spec.documents() {
        let tables: Vec<_> = sources
            .sections_of(root, doc)
            .into_iter()
            .flat_map(|sections| tables_of_sections(doc.body(), &doc.path, sections))
            .filter_map(|(_, heading, table)| match table {
                ScannedTable::Table { rows, .. } => Some((heading, rows.len())),
                ScannedTable::NoTable => None,
            })
            .collect();
        let Some((heading, _)) = tables.first() else {
            continue;
        };
        if tables.iter().all(|(_, rows)| *rows == 0) {
            empty.push(UnreadInput {
                path: relative_path(root, &doc.path),
                repo: None,
                reason: UnreadReason::CriteriaNotRead,
                message: format!("it states no criterion: the table under '{heading}' has no row"),
            });
        }
    }
    empty
}

/// The documents that hold rows under a heading that looks like a misspelled
/// criteria section: no `obligations:` source of their archetype declares it,
/// and it differs from a declared name by at most two character edits. A name
/// that promises criteria is also recognized with a colon or a note in brackets
/// behind it, and below it sentences count as rows do.
#[implements("FR-050-AC-89", "FR-050-AC-94")]
pub(crate) fn misspelled_criteria(
    spec: &Spec,
    root: &Path,
    model: &TraceabilityModel,
) -> Vec<UnreadInput> {
    let sources = CriteriaSources::of(model);
    let mut unread = Vec::new();
    for doc in spec.documents() {
        let own = sources.sections_of(root, doc);
        if own.is_empty() {
            continue;
        }
        let found = document_headings(doc.body()).into_iter().find(|heading| {
            if own.iter().any(|sections| sections.matches(heading)) {
                return false;
            }
            let bare = without_note(heading);
            let mut names = own.iter().flat_map(|sections| sections.names());
            let near = names.find(|name| {
                !name.contains('*')
                    && (edits_within(heading, name, 2)
                        || (edits_within(bare, name, 2) && promises_criteria(model, name)))
            });
            let Some(near) = near else {
                return false;
            };
            let section = SectionNames::from(heading.as_str());
            let mut tables = tables_of_sections(doc.body(), &doc.path, &section).into_iter();
            let has_text = || {
                let mut found = crate::query::sections(doc.body(), None).into_iter();
                found.any(|found| {
                    section.matches(&found.heading)
                        && crate::lint::section_subtree_text(found)
                            .lines()
                            .map(str::trim)
                            .any(|line| !line.is_empty() && !line.starts_with('|'))
                })
            };
            tables.any(|(_, _, table)| {
                matches!(table, ScannedTable::Table { rows, .. } if !rows.is_empty())
            }) || (promises_criteria(model, near) && has_text())
        });
        if let Some(heading) = found {
            let document = relative_path(root, &doc.path);
            unread.push(UnreadInput {
                message: format!(
                    "its criteria were not read: the heading '{heading}' looks like a \
                     misspelled criteria section"
                ),
                path: document,
                repo: None,
                reason: UnreadReason::CriteriaNotRead,
            });
        }
    }
    unread
}

/// A heading without a colon and without a note in brackets at its end:
/// `Acceptance Criteria` for `Acceptance Criteria (AC):`.
fn without_note(heading: &str) -> &str {
    let bare = heading.trim().trim_end_matches(':').trim_end();
    match bare.strip_suffix(')').and_then(|rest| rest.split_once('(')) {
        Some((name, _)) => name.trim_end(),
        None => bare,
    }
}

/// Whether some kind of document has to state criteria below `heading`. Such a
/// heading promises them in every other kind too.
fn promises_criteria(model: &TraceabilityModel, heading: &str) -> bool {
    let mut targets = model.trace_targets.iter();
    targets.any(|target| {
        target.required
            && (model.obligations.iter())
                .any(|source| source.target.as_deref() == Some(target.name.as_str()))
            && (target.section.as_ref()).is_some_and(|sections| sections.matches(heading.trim()))
    })
}

/// Whether `a` and `b`, ignoring case, differ by at most `limit` insertions,
/// deletions and substitutions of one character.
fn edits_within(a: &str, b: &str, limit: usize) -> bool {
    let a: Vec<char> = a.to_lowercase().chars().collect();
    let b: Vec<char> = b.to_lowercase().chars().collect();
    if a.len().abs_diff(b.len()) > limit {
        return false;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = i;
        let mut left = i + 1;
        for (cell, y) in row.iter_mut().skip(1).zip(&b) {
            let above = *cell;
            left = (diagonal + usize::from(x != y))
                .min(above + 1)
                .min(left + 1);
            diagonal = above;
            *cell = left;
        }
        if let Some(first) = row.first_mut() {
            *first = i + 1;
        }
    }
    row.last().is_some_and(|edits| *edits <= limit)
}

/// Scan the tables under the declared `sections` for every corpus document of
/// `scope`'s archetype, in corpus order.
///
/// Every section a declaration names contributes (CR-118, #272), in **document
/// order** — a matrix that groups its rows under three headings mints all
/// three tables, and the order of the rows is a property of the document rather
/// than of the order the module happened to list its headings in (NFR-006).
pub(crate) fn scan(
    spec: &Spec,
    root: &Path,
    scope: DeclaredScope<'_>,
    sections: &SectionNames,
    ctx: &mut ScanContext,
) -> Vec<ScannedRow> {
    let mut out = Vec::new();
    let mut of_archetype = 0usize;
    for doc in spec.documents() {
        // Header-tier gate first (CR-047): only an archetype-matching,
        // non-excluded document pays for a body parse.
        if doc.concept_type() != Some(scope.archetype) {
            continue;
        }
        of_archetype += 1;
        if scope.excludes(root, &doc.path) {
            continue;
        }
        // `scanned` distinguishes the two shapes `rows_of` collapsed into one
        // empty `Vec`: no declared section is there at all, and a declared
        // section that is there and holds no table (CR-117). Only the first is
        // a minting defect; the second is an empty matrix, which is a
        // repository with no tests yet.
        let scanned = tables_of_sections(doc.body(), &doc.path, sections);
        if scope.mints.is_some() && (scope.target_required || !scanned.is_empty()) {
            ctx.census.selected += 1;
            if !scanned.is_empty() {
                ctx.census.section_found += 1;
            }
        }
        if scanned.is_empty() {
            if scope.target_required {
                let id_columns = scope
                    .mints
                    .expect("only a minting declaration can require its section");
                ctx.note(
                    scope.name,
                    ScanDiagnostic::SectionMatchesNothing {
                        document: relative_path(root, &doc.path),
                        archetype: scope.archetype.to_string(),
                        sections: sections.names().to_vec(),
                        headings: document_headings(doc.body()),
                        id_columns: Some(id_columns.names().to_vec()),
                    },
                );
            }
            continue;
        }
        // Every matched section holding NO table is a silent zero: the
        // document mints nothing and neither existing diagnostic can fire.
        // One such section among others is ordinary (a parent heading whose
        // rows live under a deeper heading that is itself declared), so this is
        // a property of the document, not of a section.
        if scope.mints.is_some()
            && !scanned.is_empty()
            && !scanned
                .iter()
                .any(|(_, _, t)| matches!(t, ScannedTable::Table { .. }))
        {
            if !scope.target_required && !numbers_a_criterion(doc.body(), &doc.id, sections) {
                let document = relative_path(root, &doc.path);
                ctx.prose.insert((scope.name.to_string(), document));
            }
            ctx.note(
                scope.name,
                ScanDiagnostic::SectionHoldsNoTable {
                    document: relative_path(root, &doc.path),
                    sections: sections.names().to_vec(),
                    matched: scanned.iter().map(|(_, h, _)| h.clone()).collect(),
                },
            );
        }
        // The id-column and status-column findings describe the section
        // (FR-049-AC-30), see [`section_lacks`].
        let lacks_id = match scope.mints {
            Some(ids) => section_lacks(&scanned, &|hs| hs.iter().any(|h| ids.matches(h))),
            None => vec![false; scanned.len()],
        };
        let lacks_status = match scope.status_column {
            Some(selected) => {
                let column = selected.column();
                section_lacks(&scanned, &|hs| {
                    hs.iter().any(|h| h.eq_ignore_ascii_case(column))
                })
            }
            None => vec![false; scanned.len()],
        };
        for (((_, heading, table), lacks_id), lacks_status) in
            scanned.into_iter().zip(lacks_id).zip(lacks_status)
        {
            let ScannedTable::Table {
                headers,
                rows,
                line,
            } = table
            else {
                continue; // this section holds none; the check above covers
                          // the case where NONE of them does
            };
            // The id column is read off the CALLER's `TraceTarget`
            // (`coverage.rs` does `row.cell(&target.id_column)`), so the
            // check could equally have lived there. It lives here because
            // this is the only place that holds the table's headers when
            // the table has **no rows** — a caller iterating `ScannedRow`s
            // sees nothing to inspect — and because putting it beside the
            // section check keeps the two halves of one declaration's
            // failure in one arm each, rather than one here and one three
            // call sites away.
            //
            // Per MATCHED section since CR-118: a matrix whose `Test Case
            // Summary (plugin scope)` table is right and whose `(discovery
            // scope)` table names the wrong column has one working table and
            // one broken one, and a check over "the" table can only describe
            // one of them.
            if let Some(id_columns) = scope.mints {
                if lacks_id {
                    ctx.note(
                        scope.name,
                        ScanDiagnostic::IdColumnMatchesNothing {
                            document: relative_path(root, &doc.path),
                            section: heading.clone(),
                            id_columns: id_columns.names().to_vec(),
                            columns: headers.clone(),
                        },
                    );
                }
            }
            if let Some(selected) = scope.status_column {
                let status_column = selected.column();
                let status_shaped = headers
                    .iter()
                    .any(|header| header.to_ascii_lowercase().contains("status"));
                if lacks_status && status_shaped {
                    ctx.note(
                        scope.name,
                        ScanDiagnostic::StatusColumnMatchesNothing {
                            document: relative_path(root, &doc.path),
                            section: heading.clone(),
                            status_column: status_column.to_string(),
                            configuration_path: selected.configuration_path(),
                            columns: headers.clone(),
                            line,
                        },
                    );
                }
            }
            if let Some((reference_column, kind_column)) = scope.kind_column {
                let has = |name: &str| headers.iter().any(|h| h.eq_ignore_ascii_case(name));
                if has(reference_column) && !has(kind_column) {
                    ctx.note(
                        scope.name,
                        ScanDiagnostic::KindColumnMatchesNothing {
                            document: relative_path(root, &doc.path),
                            section: heading.clone(),
                            reference_column: reference_column.to_string(),
                            kind_column: kind_column.to_string(),
                            columns: headers.clone(),
                            line,
                        },
                    );
                }
            }
            out.extend(rows);
        }
    }
    // Counted before `exclude`: a declaration that deliberately excludes
    // all of its matches is not a missing archetype (CR-054).
    if of_archetype == 0 && scope.mints.is_some() && scope.target_required {
        ctx.note(
            scope.name,
            ScanDiagnostic::ArchetypeMatchesNothing {
                archetype: scope.archetype.to_string(),
            },
        );
    }
    out
}

/// One id a trace target minted from a section of a corpus document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MintedId {
    pub id: String,
    pub path: PathBuf,
    /// 1-based document line of the row, list item or heading; document-level
    /// frontmatter identity uses line 1.
    pub line: usize,
    /// Authored parent id for a row target declaring parent linkage.
    pub parent_id: Option<String>,
    /// Authored value used by a parent-group all-children warning.
    pub child_group_value: Option<String>,
}

/// Every id `target` mints in corpus order by whichever source its `from:`
/// selects (FR-050-AC-60, FR-050-AC-70).
#[implements("FR-050-AC-71", "FR-050-AC-74")]
pub(crate) fn mint(
    spec: &Spec,
    root: &Path,
    target: &TraceTarget,
    model_exclude: &ExcludeSet,
    ctx: &mut ScanContext,
) -> Vec<MintedId> {
    let exclude = ExcludeSet::compile_validated(&target.exclude);
    let scope = DeclaredScope {
        name: &target.name,
        archetype: &target.archetype,
        exclude: &exclude,
        model_exclude,
        mints: target.id_columns(),
        status_column: None,
        kind_column: None,
        target_required: target.required,
    };
    match &target.source {
        TraceTargetSource::FrontmatterId => {
            let mut out = Vec::new();
            let mut of_archetype = 0usize;
            for doc in spec.documents() {
                if doc.concept_type() != Some(scope.archetype) {
                    continue;
                }
                of_archetype += 1;
                if scope.excludes(root, &doc.path) {
                    continue;
                }
                if doc.id.is_empty() {
                    continue;
                }
                out.push(MintedId {
                    id: doc.id.clone(),
                    path: doc.path.clone(),
                    // Frontmatter identity belongs to the document as a
                    // whole; there is no body row or heading location.
                    line: 1,
                    parent_id: None,
                    child_group_value: None,
                });
            }
            if of_archetype == 0 && target.required {
                ctx.note(
                    &target.name,
                    ScanDiagnostic::ArchetypeMatchesNothing {
                        archetype: target.archetype.clone(),
                    },
                );
            }
            out
        }
        TraceTargetSource::TableRow { id_column } => {
            let rows = scan(
                spec,
                root,
                scope,
                target
                    .section
                    .as_ref()
                    .expect("validated table target section"),
                ctx,
            );
            let strays = stray_rows(spec, root, scope, target.section.as_ref());
            let found = ids_outside(spec, rows.iter().chain(&strays), id_column);
            for (row, id) in found {
                ctx.note(
                    &target.name,
                    ScanDiagnostic::IdOutsideIdColumn {
                        document: relative_path(root, &row.path),
                        id: id.to_string(),
                        id_columns: id_column.names().to_vec(),
                        // A row in no table has no columns of its own.
                        columns: if strays.iter().any(|stray| std::ptr::eq(stray, row)) {
                            Vec::new()
                        } else {
                            row.columns.clone()
                        },
                        line: row.line,
                    },
                );
            }
            rows.into_iter()
                .flat_map(|row| {
                    row.ids(id_column)
                        .into_iter()
                        .map(|id| MintedId {
                            id: id.to_string(),
                            path: row.path.clone(),
                            line: row.line,
                            parent_id: target
                                .parent_id_column
                                .as_deref()
                                .and_then(|column| row.cell(column))
                                .map(str::to_string),
                            child_group_value: target
                                .all_children_value_warning
                                .as_ref()
                                .and_then(|warning| row.cell(&warning.column))
                                .map(str::to_string),
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        }
        TraceTargetSource::ListItem { pattern } => scan_text(
            spec,
            root,
            scope,
            target
                .section
                .as_ref()
                .expect("validated list target section"),
            TextSource::ListItem,
            pattern,
            ctx,
        ),
        TraceTargetSource::Heading { pattern } => scan_text(
            spec,
            root,
            scope,
            target
                .section
                .as_ref()
                .expect("validated heading target section"),
            TextSource::Heading,
            pattern,
            ctx,
        ),
    }
}

/// The cells that hold an id of the document's own series in a table without
/// the id column, when no row of the corpus gives that id (FR-049-AC-34). A
/// legend grid that names only minted ids yields none.
///
/// The series of a document are those of the ids it mints. One that mints none
/// has every id that begins with its own, `FR-001-AC-1` in `FR-001`. A short
/// criterion id, `AC-2`, stands for the document's own `FR-001-AC-2`.
#[implements("FR-049-AC-34")]
fn ids_outside<'r>(
    spec: &Spec,
    rows: impl Iterator<Item = &'r ScannedRow> + Clone,
    id_columns: &IdColumns,
) -> Vec<(&'r ScannedRow, &'r str)> {
    let has_column = |row: &ScannedRow| row.columns.iter().any(|h| id_columns.matches(h));
    let mut minted: BTreeSet<&str> = BTreeSet::new();
    let mut stems: BTreeMap<&Path, BTreeSet<&str>> = BTreeMap::new();
    for row in rows.clone().filter(|row| has_column(row)) {
        for id in row.ids(id_columns) {
            let id = undecorated(id);
            minted.insert(id);
            stems.entry(&row.path).or_default().extend(stem_of(id));
        }
    }
    let outside: Vec<&ScannedRow> = rows.filter(|row| !has_column(row)).collect();
    if outside.is_empty() {
        return Vec::new();
    }
    let documents: BTreeMap<&Path, &str> = spec
        .documents()
        .iter()
        .map(|document| (document.path.as_path(), document.id.as_str()))
        .collect();
    let mut out = Vec::new();
    for row in outside {
        let path = row.path.as_path();
        let is_own = |id: &str| {
            stem_of(id).is_some_and(|stem| match stems.get(path) {
                Some(stems) => stems.contains(stem),
                None => documents.get(path).is_some_and(|document| {
                    !document.is_empty()
                        && stem
                            .strip_prefix(document)
                            .is_some_and(|rest| rest.starts_with('-'))
                }),
            })
        };
        for column in &row.columns {
            let Some(id) = row.cell(column).map(undecorated) else {
                continue;
            };
            let whole = documents
                .get(path)
                .filter(|document| !document.is_empty() && is_short_criterion_id(id))
                .map(|document| format!("{document}-{id}"));
            let whole = whole.as_deref().unwrap_or(id);
            if (is_own(id) || is_own(whole)) && !minted.contains(id) && !minted.contains(whole) {
                out.push((row, id));
            }
        }
    }
    out
}

/// An id cell without the Markdown emphasis or code marks around it, and
/// without a link around it: `FR-001-AC-2` of `**[FR-001-AC-2](#x)**`.
pub(crate) fn undecorated(cell: &str) -> &str {
    let bare = trim_marks(cell);
    let linked = bare
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .filter(|(_, target)| {
            (target.starts_with('(') && target.ends_with(')'))
                || (target.starts_with('[') && target.ends_with(']'))
        });
    linked.map_or(bare, |(text, _)| trim_marks(text))
}

/// A cell without the code and emphasis marks around it.
pub(crate) fn trim_marks(cell: &str) -> &str {
    cell.trim_matches(|c: char| matches!(c, '`' | '*' | '_') || c.is_whitespace())
}

/// True for `AC-2` and `VC-2`, a criterion id without its document's.
fn is_short_criterion_id(id: &str) -> bool {
    id.strip_prefix("AC-")
        .or_else(|| id.strip_prefix("VC-"))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// The text of an id before its last number: `FR-001-AC-` of `FR-001-AC-1`.
/// `None` for a text that is no such id.
fn stem_of(id: &str) -> Option<&str> {
    let stem = id.trim_end_matches(|c: char| c.is_ascii_digit());
    (stem.len() < id.len() && !stem.is_empty() && !stem.contains(char::is_whitespace))
        .then_some(stem)
}

/// The rows in no table (see [`crate::query::stray_rows_of`]) under the
/// declared `sections` of the documents [`scan`] reads, each cell under a
/// column that no declaration can name. A line of text there that gives a
/// criterion its number, as in a list below the table, is a row with that id.
#[implements("FR-049-AC-37")]
fn stray_rows(
    spec: &Spec,
    root: &Path,
    scope: DeclaredScope<'_>,
    sections: Option<&SectionNames>,
) -> Vec<ScannedRow> {
    fn collect<'d>(
        found: &'d [QuireSection],
        sections: &SectionNames,
        (document, declared): (&str, Option<&'d str>),
        out: &mut Vec<(Vec<String>, usize)>,
    ) {
        for section in found {
            let is_declared = sections.matches(&section.heading);
            let declared = declared.or(is_declared.then_some(section.heading.as_str()));
            if let Some(heading) = declared {
                out.extend(crate::query::stray_rows_of(section));
                let lines = crate::query::loose_lines_of(section).into_iter();
                out.extend(lines.filter_map(|(line, at)| {
                    let id = (!line.contains('|')).then(|| numbered(line, document, heading));
                    Some((vec![id??], at))
                }));
            }
            collect(&section.children, sections, (document, declared), out);
        }
    }
    let Some(sections) = sections else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for doc in spec.documents() {
        if doc.concept_type() != Some(scope.archetype) || scope.excludes(root, &doc.path) {
            continue;
        }
        let mut rows = Vec::new();
        collect(&doc.body().sections, sections, (&doc.id, None), &mut rows);
        let line_offset = crate::validate_document::body_line_offset(doc.raw());
        for (cells, line) in rows {
            let columns: Vec<String> = (0..cells.len()).map(|i| format!("\0{i}")).collect();
            out.push(ScannedRow {
                path: doc.path.clone(),
                cells: columns
                    .iter()
                    .cloned()
                    .zip(cells.iter().map(|cell| cell.trim().to_string()))
                    .collect(),
                columns,
                section: 0,
                line: line_offset + line + 1,
            });
        }
    }
    out
}

/// Words that make a line about an id a sentence, when they follow it directly.
const SENTENCE_WORDS: [&str; 30] = [
    "and", "applies", "apply", "are", "as", "covers", "for", "from", "had", "has", "have", "hold",
    "holds", "in", "is", "names", "needs", "of", "on", "or", "remain", "remains", "says", "stay",
    "stays", "through", "to", "was", "were", "with",
];

/// Words that say that an id has no criterion any more.
const RETIRED_WORDS: [&str; 14] = [
    "deleted",
    "deprecated",
    "dropped",
    "merged",
    "moved",
    "obsolete",
    "removed",
    "replaced",
    "reserved",
    "retired",
    "superseded",
    "unused",
    "void",
    "withdrawn",
];

/// The criterion id that a line of text gives its criterion, whole: `FR-001-AC-3`
/// for `- FR-001-AC-3: it stops.`, `**FR-001-AC-3** It stops.` and, below
/// `Acceptance Criteria` of FR-001, `AC-3: it stops.` A sentence about an id,
/// such as `FR-001-AC-3 is withdrawn.`, gives none.
#[implements("FR-049-AC-37")]
fn numbered(line: &str, document: &str, heading: &str) -> Option<String> {
    static NUMBERED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?x)^\s*(?:(?:[-+*]|\d+[.)])\s+)?(?:\[[\ xX]\]\s+)?(?:[A-Za-z]+\ )?[*_`\[(]*
              (?P<id>(?P<stem>[A-Za-z][\w-]*-)?(?P<letters>[A-Za-z]+)-\d+)
              [*_`\])]*(?:\([^)\s]*\))?(?P<mark>\s*[:.\x{2013}\x{2014}-](?:\s|[*_`]|$))?
              [*_`\s(]*(?P<word>[A-Za-z]*)(?P<more>.*)$",
        )
        .expect("a valid pattern")
    });
    let found = NUMBERED.captures(line)?;
    let (word, more) = (found["word"].to_lowercase(), found["more"].trim_start());
    let is_list_of_ids = word.is_empty() && more.starts_with([',', '.', '/', '&']);
    let is_sentence = found.name("mark").is_none() && SENTENCE_WORDS.contains(&word.as_str());
    if is_list_of_ids || is_sentence || RETIRED_WORDS.contains(&word.as_str()) {
        return None;
    }
    let id = &found["id"];
    let has_stem = found.name("stem").is_some();
    (has_stem || stands_for(&found["letters"], heading.trim())).then(|| {
        if has_stem || document.is_empty() {
            id.to_owned()
        } else {
            format!("{document}-{id}")
        }
    })
}

/// The non-table sources [`scan_text`] reads.
#[derive(Debug, Clone, Copy)]
enum TextSource {
    ListItem,
    Heading,
}

/// The `list_item` / `heading` half of [`mint`]: capture group 1 of `pattern`
/// over each list item in a declared section's own content, or over each
/// heading nested under a declared section.
fn scan_text(
    spec: &Spec,
    root: &Path,
    scope: DeclaredScope<'_>,
    sections: &SectionNames,
    source: TextSource,
    pattern: &str,
    ctx: &mut ScanContext,
) -> Vec<MintedId> {
    let Ok(pattern) = regex::Regex::new(pattern) else {
        return Vec::new(); // patterns are validated at module load
    };
    let id_of = |text: &str| {
        pattern
            .captures(text)
            .and_then(|caps| caps.get(1))
            .map(|m| m.as_str().trim().to_string())
            .filter(|id| !id.is_empty())
    };
    let mut out = Vec::new();
    let mut of_archetype = 0usize;
    for doc in spec.documents() {
        if doc.concept_type() != Some(scope.archetype) {
            continue;
        }
        of_archetype += 1;
        if scope.excludes(root, &doc.path) {
            continue;
        }
        let body = doc.body();
        let matched: Vec<&crate::ast::QuireSection> = crate::query::sections(body, None)
            .into_iter()
            .filter(|sec| sections.matches(&sec.heading))
            .collect();
        if scope.target_required || !matched.is_empty() {
            ctx.census.selected += 1;
            if !matched.is_empty() {
                ctx.census.section_found += 1;
            }
        }
        if matched.is_empty() {
            if scope.target_required {
                ctx.note(
                    scope.name,
                    ScanDiagnostic::SectionMatchesNothing {
                        document: relative_path(root, &doc.path),
                        archetype: scope.archetype.to_string(),
                        sections: sections.names().to_vec(),
                        headings: document_headings(body),
                        id_columns: None,
                    },
                );
            }
            continue;
        }
        let line_offset = crate::validate_document::body_line_offset(&body.raw);
        let mut minted_headings = BTreeSet::new();
        for sec in matched {
            match source {
                TextSource::ListItem => {
                    for (rel, text) in crate::query::list_item_lines(&sec.content) {
                        if let Some(id) = id_of(text) {
                            out.push(MintedId {
                                id,
                                path: doc.path.clone(),
                                // Same arithmetic as a table row in `table_in`.
                                line: line_offset + sec.start_line + rel + 2,
                                parent_id: None,
                                child_group_value: None,
                            });
                        }
                    }
                }
                TextSource::Heading => {
                    let mut nested = Vec::new();
                    collect_nested(&sec.children, &mut nested);
                    for child in nested {
                        // A matched section nested in another matched section
                        // is walked twice; each heading still mints once.
                        if !minted_headings.insert(child.start_line) {
                            continue;
                        }
                        if let Some(id) = id_of(&child.heading) {
                            out.push(MintedId {
                                id,
                                path: doc.path.clone(),
                                line: line_offset + child.start_line + 1,
                                parent_id: None,
                                child_group_value: None,
                            });
                        }
                    }
                }
            }
        }
    }
    if of_archetype == 0 && scope.target_required {
        ctx.note(
            scope.name,
            ScanDiagnostic::ArchetypeMatchesNothing {
                archetype: scope.archetype.to_string(),
            },
        );
    }
    out
}

/// Every section below `sections`, depth first in document order.
fn collect_nested<'d>(
    sections: &'d [crate::ast::QuireSection],
    out: &mut Vec<&'d crate::ast::QuireSection>,
) {
    for sec in sections {
        out.push(sec);
        collect_nested(&sec.children, out);
    }
}

/// A path relative to the scope root, `/`-separated so declarations and reports
/// are stable across platforms. Paths outside the root are used as-is.
pub(crate) fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

/// What one **matched** section offered a declared scan (CR-117).
///
/// Two of the three cases `rows_of` used to answer with the same empty `Vec`.
/// The third — no section by that name at all — is not a
/// variant here since CR-118: with several names to try, "not found" is a fact
/// about the whole declaration rather than about one section, and
/// [`tables_of`] says it by returning nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScannedTable {
    /// The section is there and holds no table.
    NoTable,
    /// The table, with its headers kept alongside its rows — a zero-row table
    /// still has columns to check an `id_column` against.
    Table {
        headers: Vec<String>,
        rows: Vec<ScannedRow>,
        /// 1-based document line of the authored table header.
        line: usize,
    },
}

/// The rows of every declared section's table in one document.
///
/// The lossy view of [`tables_of`], kept for the callers that only ever wanted
/// rows (`crate::obligation`'s per-document harvest).
pub(crate) fn rows_of(
    doc: &QuireDocument,
    path: &Path,
    sections: &SectionNames,
) -> Vec<ScannedRow> {
    tables_of(doc, path, sections)
        .into_iter()
        .flat_map(|(_, table)| match table {
            ScannedTable::Table { rows, .. } => rows,
            ScannedTable::NoTable => Vec::new(),
        })
        .collect()
}

/// Every table under every section of `doc` a declaration names, those under
/// deeper headings included, in document order, paired with the heading of the
/// declared section (CR-118, FR-049-AC-23, FR-049-AC-33). Several
/// tables under one heading appear as several entries sharing that heading.
///
/// An empty result is the one shape that means **no declared section is in this
/// document at all** — the `section-matches-nothing` defect, whose near-miss
/// list the caller derives once from [`document_headings`]. A section that is
/// present and holds no table is an entry whose value is
/// [`ScannedTable::NoTable`], which is an empty matrix rather than a
/// declaration fault.
pub(crate) fn tables_of(
    doc: &QuireDocument,
    path: &Path,
    sections: &SectionNames,
) -> Vec<(String, ScannedTable)> {
    tables_of_sections(doc, path, sections)
        .into_iter()
        .map(|(_, heading, table)| (heading, table))
        .collect()
}

/// [`tables_of`] with the ordinal of the matched section each table sits
/// under, so a check can treat the section, not the heading text, as the unit
/// (two sections may share a heading, CR-118).
#[implements("FR-049-AC-33")]
pub(crate) fn tables_of_sections(
    doc: &QuireDocument,
    path: &Path,
    sections: &SectionNames,
) -> Vec<SectionTable> {
    scan_sections(doc, path, sections, false).tables
}

/// [`tables_of_sections`] as the checks over hand-written tables read it: a
/// header is read without its code, emphasis or link marks, and every line
/// that looks like a row and is not read as one is returned too.
pub(crate) fn plain_tables(
    doc: &QuireDocument,
    path: &Path,
    sections: &SectionNames,
) -> PlainTables {
    scan_sections(doc, path, sections, true)
}

/// What [`plain_tables`] found.
pub(crate) struct PlainTables {
    pub tables: Vec<SectionTable>,
    pub unread: Vec<UnreadRow>,
}

/// A line of a declared section whose content a table reader would lose.
pub(crate) struct UnreadRow {
    /// 1-based document line.
    pub line: usize,
    /// The line as written, trimmed.
    pub text: String,
    /// The line read under the columns of the table above it; `None` when no
    /// table is above it, or when it is a row of a table already.
    pub row: Option<ScannedRow>,
    /// A table row with text in more cells than the header has, the rest of
    /// which is cut; otherwise a line that belongs to no table.
    pub overfull: bool,
}

fn scan_sections(
    doc: &QuireDocument,
    path: &Path,
    sections: &SectionNames,
    plain: bool,
) -> PlainTables {
    let mut scan = SectionScan {
        plain,
        unread: Vec::new(),
        path,
        sections,
        // The frontmatter's line count: a body line plus this, plus one, is
        // the 1-based document line `validate` findings use (#210).
        line_offset: crate::validate_document::body_line_offset(&doc.raw),
        matched: 0,
        out: Vec::new(),
    };
    scan.walk(&doc.sections, None);
    PlainTables {
        tables: scan.out,
        unread: scan.unread,
    }
}

/// The walk behind [`tables_of_sections`].
struct SectionScan<'a> {
    path: &'a Path,
    sections: &'a SectionNames,
    line_offset: usize,
    /// How many declared sections were met so far.
    matched: usize,
    out: Vec<SectionTable>,
    /// Whether this is the reading of [`plain_tables`].
    plain: bool,
    unread: Vec<UnreadRow>,
}

impl SectionScan<'_> {
    /// Read `sections` and what is below them. A table belongs to the nearest
    /// declared section around it, `inside`, so none is read twice.
    fn walk(&mut self, sections: &[QuireSection], inside: Option<(usize, &str)>) {
        for section in sections {
            if !self.sections.matches(&section.heading) {
                self.read(section, inside);
                self.walk(&section.children, inside);
                continue;
            }
            let ordinal = self.matched;
            self.matched += 1;
            let heading = section.heading.trim();
            let at = self.out.len();
            self.read(section, Some((ordinal, heading)));
            self.walk(&section.children, Some((ordinal, heading)));
            if !self.out[at..].iter().any(|(o, _, _)| *o == ordinal) {
                self.out
                    .insert(at, (ordinal, heading.to_string(), ScannedTable::NoTable));
            }
        }
    }

    fn read(&mut self, section: &QuireSection, inside: Option<(usize, &str)>) {
        let Some((ordinal, heading)) = inside else {
            return;
        };
        let found = crate::query::tables_of(section);
        if self.plain {
            self.read_unread(section, &found, ordinal);
        }
        for found in found {
            let table = self.scanned(found, ordinal);
            self.out.push((ordinal, heading.to_string(), table));
        }
    }

    /// The lines of `section`'s own text that look like rows and that `found`,
    /// its tables, does not read: the rows outside every table (FR-010) and
    /// the rows with text beyond the last column.
    fn read_unread(&mut self, section: &QuireSection, found: &[LocatedTable], ordinal: usize) {
        // The content begins on the line after the heading.
        let first = section.start_line + 1;
        let lines: Vec<&str> = section.content.split('\n').collect();
        let tables: Vec<&LocatedTable> = found
            .iter()
            .filter(|table| !table.is_ruled_row(&lines, first))
            .collect();
        let extents: Vec<TableLines> = tables.iter().map(|table| table.lines_from(first)).collect();
        let before = self.columns_before(ordinal);
        let mut unread: BTreeMap<usize, UnreadRow> = BTreeMap::new();
        for index in rows_outside_tables(&lines, &extents, before.as_deref()) {
            let body = first + index;
            let text = lines[index].trim();
            let columns = tables
                .iter()
                .rev()
                .find(|table| table.header_line <= body)
                .map(|table| self.columns(table))
                .or_else(|| before.clone());
            let cells = crate::query::split_row_unescaped(text);
            let row = columns.map(|columns| self.row(&columns, &cells, ordinal, body));
            unread.insert(body, self.unread_row(body, text, row, false));
        }
        for table in tables {
            let width = table.table.headers.len();
            for &body in &table.row_lines {
                let text = lines[body - first].trim();
                if text.starts_with("<!--") {
                    continue;
                }
                let cells = crate::query::split_row_unescaped(text);
                if cells.iter().skip(width).any(|cell| !cell.is_empty()) {
                    unread.insert(body, self.unread_row(body, text, None, true));
                }
            }
        }
        self.unread.extend(unread.into_values());
    }

    fn unread_row(
        &self,
        body: usize,
        text: &str,
        row: Option<ScannedRow>,
        overfull: bool,
    ) -> UnreadRow {
        UnreadRow {
            line: self.line_offset + body + 1,
            text: text.to_string(),
            row,
            overfull,
        }
    }

    /// The columns of the last table read so far in the section `ordinal`,
    /// which is above a line of a later subsection.
    fn columns_before(&self, ordinal: usize) -> Option<Vec<String>> {
        self.out
            .iter()
            .rev()
            .filter(|(o, _, _)| *o == ordinal)
            .find_map(|(_, _, table)| match table {
                ScannedTable::Table { headers, .. } => Some(headers.clone()),
                ScannedTable::NoTable => None,
            })
    }

    fn columns(&self, table: &LocatedTable) -> Vec<String> {
        table
            .table
            .headers
            .iter()
            .map(|h| if self.plain { undecorated(h) } else { h.trim() }.to_string())
            .collect()
    }

    fn row(&self, columns: &[String], cells: &[String], section: usize, line: usize) -> ScannedRow {
        let cells = cells
            .iter()
            .map(|cell| cell.trim().to_string())
            .chain(std::iter::repeat(String::new()));
        ScannedRow {
            path: self.path.to_path_buf(),
            cells: columns.iter().cloned().zip(cells).collect(),
            columns: columns.to_vec(),
            section,
            line: self.line_offset + line + 1,
        }
    }

    fn scanned(&self, found: LocatedTable, section: usize) -> ScannedTable {
        let columns = self.columns(&found);
        let rows = found
            .rows()
            .map(|(row, line)| self.row(&columns, row, section, line))
            .collect();
        ScannedTable::Table {
            line: self.line_offset + found.header_line + 1,
            headers: columns,
            rows,
        }
    }
}

/// One table (or [`ScannedTable::NoTable`]) with its matched-section ordinal
/// and heading.
pub(crate) type SectionTable = (usize, String, ScannedTable);

/// Per entry: whether a column finding for a section is raised here. A section
/// holds several tables (FR-049-AC-23) and the finding describes the section
/// (FR-049-AC-30), so it is raised on the section's first table, and only when
/// no table of that section satisfies `has`; a legend grid after the matrix
/// raises none.
pub(crate) fn section_lacks(
    scanned: &[SectionTable],
    has: &dyn Fn(&[String]) -> bool,
) -> Vec<bool> {
    scanned
        .iter()
        .enumerate()
        .map(|(i, (ordinal, _, _))| {
            let first = !scanned[..i].iter().any(|(o, _, _)| o == ordinal);
            first
                && !scanned.iter().any(|(o, _, t)| {
                    o == ordinal && matches!(t, ScannedTable::Table { headers, .. } if has(headers))
                })
        })
        .collect()
}

/// Every heading the document carries, in document order, deduped.
///
/// The near-miss list a `section-matches-nothing` message names. Deduped
/// because a document repeating `### Notes` under six parents would spend the
/// whole message saying so, and the reader is scanning for the one heading that
/// looks like the declared one.
fn document_headings(doc: &QuireDocument) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for section in crate::query::sections(doc, None) {
        let heading = section.heading.trim();
        if !heading.is_empty() && !out.iter().any(|h| h == heading) {
            out.push(heading.to_string());
        }
    }
    out
}

/// Letters before a number that name a standard or a method, not a criterion.
const NAMES_WITH_NUMBERS: [&str; 21] = [
    "AES", "ANSI", "BS", "CRC", "CVE", "CWE", "DIN", "DO", "EN", "HTTP", "IEC", "IEEE", "IP",
    "ISO", "MD", "NIST", "RFC", "RSA", "SHA", "TLS", "UTF",
];

/// Whether plain text of the declared sections gives a criterion its number. A
/// line does when it begins with an id before a colon (`CON-1:`, `Constraint
/// C1:`), or with one whose letters stand for the section (`C1.` or `**CON-1**`
/// below `Constraints`). So does an id of the document with such letters
/// anywhere. A line that begins with `SHA-256` or with the id of another
/// requirement does not.
#[implements("FR-050-AC-93")]
fn numbers_a_criterion(doc: &QuireDocument, id: &str, sections: &SectionNames) -> bool {
    static LABEL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?x)^[\W\d_]*(?:[A-Za-z]+\ )??
              (?:[A-Za-z]+-\d+-)?(?P<letters>[A-Za-z]+)(?P<gap>[-\ ]?)\d+[a-z]?
              (?P<end>[*_`]*:(?:[\s*_`]|$)|[^\w-]|$)",
        )
        .expect("a valid pattern")
    });
    let below = format!("{id}-");
    let matched = |section: &&QuireSection| sections.matches(section.heading.trim());
    (crate::query::sections(doc, None).into_iter())
        .filter(matched)
        .any(|section| {
            let text = crate::lint::section_subtree_text(section);
            let heading = section.heading.trim();
            let mut own = text.split(&below).skip(1).map(|rest| {
                let word = rest.split(|sign: char| !sign.is_alphabetic());
                word.into_iter().next().unwrap_or_default()
            });
            (!id.is_empty() && own.any(|letters| stands_for(letters, heading)))
                || text.lines().any(|line| {
                    LABEL.captures(line).is_some_and(|label| {
                        // `Step 1:` numbers a step, and `AC 1:` a criterion.
                        let is_word = &label["gap"] == " " && label["letters"].len() > 3;
                        let is_name = NAMES_WITH_NUMBERS
                            .contains(&label["letters"].to_ascii_uppercase().as_str());
                        (label["end"].contains(':') && !is_word && !is_name)
                            || stands_for(&label["letters"], heading)
                    })
                })
        })
}

/// Whether `letters` begin `heading` or are the first letters of its words:
/// `CON` and `C` for `Constraints`, `AC` for `Acceptance Criteria`.
fn stands_for(letters: &str, heading: &str) -> bool {
    let (letters, heading) = (letters.to_lowercase(), heading.to_lowercase());
    let initials: String = (heading.split_whitespace())
        .filter_map(|word| word.chars().next())
        .collect();
    !letters.is_empty() && (heading.starts_with(&letters) || initials.starts_with(&letters))
}

/// Normalize a reference cell before ids are extracted, per the declaration's
/// opt-in flags (CR-015). Both consumers — FR-049's dangling check and FR-050's
/// rollup — call this, so they cannot disagree about what a cell contains.
///
/// `strip_annotations` removes parenthetical spans, so a qualifier never
/// contributes a reference. `expand_ranges` rewrites `FR-001..FR-003` into
/// `FR-001, FR-002, FR-003`; a range whose ends disagree on prefix, or whose
/// bounds are inverted, is left untouched for the pattern to reject.
/// Run to a **fixpoint** (CR-069). One pass leaves a chained range half-read:
/// `FR-001..FR-003..FR-005` expands its leftmost range and leaves `..FR-005`
/// behind, which the declaration's pattern then rejects — so a cell the engine
/// could have read reports as a dangling trace reference instead. Nested
/// annotations behave the same way, `((a))` needing two passes.
///
/// **[RAN]** before changing it: zero cells across the 237 `~/dev` spec bundles
/// contain a chained range, so this closes a latent defect and moves no current
/// output.
///
/// Each pass consumes at least one `..` it can expand, and an expansion emits
/// comma-separated ids containing no `..` of its own, so the loop terminates.
/// The bound is a guard on the fuzz surface, not the termination argument.
pub(crate) fn normalize_reference_cell(
    cell: &str,
    strip_annotations: bool,
    expand_ranges: bool,
) -> String {
    const MAX_PASSES: usize = 16;
    let mut out = cell.to_string();
    for pass in 0..MAX_PASSES {
        let mut once = out.clone();
        if strip_annotations {
            once = re_parenthetical().replace_all(&once, " ").to_string();
        }
        if expand_ranges {
            once = re_range()
                .replace_all(&once, |caps: &regex::Captures<'_>| expand(caps))
                .to_string();
        }
        if once == out {
            return out;
        }
        out = once;
        // Reaching the ceiling means the termination argument above is wrong —
        // each pass consumes at least one `..` and an expansion emits none — so
        // it would take a cell with 16 chained ranges. Fail in tests rather than
        // silently returning a non-fixpoint the pattern will then reject
        // (CR-072).
        debug_assert!(
            pass + 1 < MAX_PASSES,
            "normalize_reference_cell did not converge in {MAX_PASSES} passes: {cell:?}"
        );
    }
    out
}

/// Expand one matched range, or return it unchanged when it is not a coherent
/// same-stem ascending range.
///
/// A stem is everything before the final number, so `IT-002-SC-01` has stem
/// `IT-002-SC` and number `01`. The end of a range is either a full id with the
/// same stem or a bare number (the short form, `FR-012-AC-1..3`).
fn expand(caps: &regex::Captures<'_>) -> String {
    let whole = caps.get(0).map_or("", |m| m.as_str()).to_string();
    let (stem, from) = (&caps[1], &caps[2]);
    let (end_stem, to) = (caps.get(3).map(|m| m.as_str()), &caps[4]);
    if end_stem.is_some_and(|end| end != stem) {
        return whole; // `FR-001..NFR-003` is not a range
    }
    let width = from.len();
    let (Ok(start), Ok(end)) = (from.parse::<u32>(), to.parse::<u32>()) else {
        return whole;
    };
    if end < start || end - start > MAX_RANGE_SPAN {
        return whole;
    }
    (start..=end)
        .map(|n| format!("{stem}-{n:0width$}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A range wider than this is treated as authoring noise rather than expanded —
/// it would swamp the report with ids nobody enumerated deliberately.
const MAX_RANGE_SPAN: u32 = 200;

fn re_parenthetical() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"\([^)]*\)").expect("parenthetical regex"))
}

fn re_range() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        regex::Regex::new(
            r"([A-Za-z]+(?:-\d+-[A-Za-z]+)*)-(\d+)\s*\.\.\s*(?:([A-Za-z]+(?:-\d+-[A-Za-z]+)*)-)?(\d+)",
        )
        .expect("range regex")
    })
}

/// The stable machine reason for a scan diagnostic — one vocabulary, so
/// `quire validate` and `quire coverage` cannot disagree about what to call
/// the same finding (CR-054).
pub(crate) fn scan_reason(diagnostic: &ScanDiagnostic) -> &'static str {
    match diagnostic {
        ScanDiagnostic::ArchetypeMatchesNothing { .. } => "archetype-matches-nothing",
        ScanDiagnostic::SectionMatchesNothing { .. } => "section-matches-nothing",
        ScanDiagnostic::SectionHoldsNoTable { .. } => "section-holds-no-table",
        ScanDiagnostic::IdColumnMatchesNothing { .. } => "id-column-matches-nothing",
        ScanDiagnostic::StatusColumnMatchesNothing { .. } => "status-column-matches-nothing",
        ScanDiagnostic::KindColumnMatchesNothing { .. } => "kind-column-matches-nothing",
        ScanDiagnostic::IdOutsideIdColumn { .. } => "id-outside-id-column",
    }
}

/// How many near-miss names a message lists before it stops.
///
/// A message is read by somebody comparing two strings, and past a dozen the
/// list stops being a comparison and becomes a document dump —
/// `agent-ix/identity`'s matrix carries roughly thirty headings.
const NAMES_SHOWN: usize = 12;

/// Every declared entry as `'a', 'b'`, never truncated: a message naming some of
/// the entries a declaration lists leaves its reader to guess the rest (AC-63).
fn declared_list(names: &[String]) -> String {
    names
        .iter()
        .map(|n| format!("'{n}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `'a', 'b', 'c'`, capped, with the remainder counted rather than dropped.
fn quoted_list(names: &[String]) -> String {
    if names.is_empty() {
        return "none at all".to_string();
    }
    let mut out = names
        .iter()
        .take(NAMES_SHOWN)
        .map(|n| format!("'{n}'"))
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > NAMES_SHOWN {
        out.push_str(&format!(" and {} more", names.len() - NAMES_SHOWN));
    }
    out
}

/// The path a scan diagnostic is about and its human message.
///
/// A declaration-level fault has no single document to point at, so its path is
/// the scope root. The two minting faults do, and theirs is the document
/// (FR-050-AC-33): the fix is a one-word edit in one file, and a finding that
/// cannot say which file leaves the reader to grep for it.
///
/// Every message names **what was found and what was declared**, in that order.
/// "the declared id column was not found" is a sentence a reader cannot act on
/// without opening two files; naming both values makes the diff the sentence.
pub(crate) fn scan_finding(
    declaration: &str,
    diagnostic: &ScanDiagnostic,
    root: &Path,
) -> (PathBuf, String) {
    match diagnostic {
        ScanDiagnostic::ArchetypeMatchesNothing { archetype } => (
            root.to_path_buf(),
            format!(
                "declaration '{declaration}' declares archetype '{archetype}', which no \
                 document in the corpus has — it scans nothing and mints no rows"
            ),
        ),
        ScanDiagnostic::SectionMatchesNothing {
            document,
            archetype,
            sections,
            headings,
            id_columns,
        } => (
            root.join(document),
            match id_columns {
                Some(id_columns) => format!(
                    "declaration '{declaration}' selected {document} by archetype \
                     '{archetype}' and found no section matching {} in it — the headings the \
                     document has are {}. The declared table is never reached, so every id \
                     under it is stranded and the document mints nothing. The declared id \
                     column(s) {} could NOT be checked either: fix the heading first, \
                     then confirm that column exists, or the same rows come back unminted \
                     for the second reason",
                    // EVERY declared name (CR-118). A declaration naming three
                    // headings and a message naming one leaves its reader to guess
                    // which of the three to spell like the document.
                    quoted_list(sections),
                    quoted_list(headings),
                    declared_list(id_columns)
                ),
                None => format!(
                    "declaration '{declaration}' selected {document} by archetype \
                     '{archetype}' and found no section matching {} in it — the headings the \
                     document has are {}. Every id under the declared section is stranded \
                     and the document mints nothing",
                    quoted_list(sections),
                    quoted_list(headings)
                ),
            },
        ),
        ScanDiagnostic::SectionHoldsNoTable {
            document,
            sections,
            matched,
        } => (
            root.join(document),
            format!(
                "declaration '{declaration}' found {} in {document} — every section it \
                 declares that this document has — and not one of them holds a table, \
                 nor does a heading below them. A table in a code block is an example. The \
                 declared sections are {}. The document mints nothing. If its rows are under \
                 other headings, declare those",
                quoted_list(matched),
                quoted_list(sections)
            ),
        ),
        ScanDiagnostic::IdColumnMatchesNothing {
            document,
            section,
            id_columns,
            columns,
        } => (
            root.join(document),
            format!(
                "declaration '{declaration}' declares id column(s) {}, none of which the \
                 table under '{section}' in {document} has — the columns it has \
                 are {}. The rows are read and none of them yields an id, so the document \
                 mints nothing and every row it should have minted reports with no \
                 identity",
                declared_list(id_columns),
                quoted_list(columns)
            ),
        ),
        ScanDiagnostic::StatusColumnMatchesNothing {
            document,
            section,
            status_column,
            configuration_path,
            columns,
            ..
        } => (
            root.join(document),
            format!(
                "declaration '{declaration}' uses configured status column \
                 '{status_column}', which the table under '{section}' in {document} \
                 does not have — the columns it has are {}. Status classification \
                 was skipped, so complete-but-unbacked rows could not be checked. \
                 Align `{configuration_path}` with the authored header or \
                 rename the document column; the engine will not guess between \
                 those change targets",
                quoted_list(columns)
            ),
        ),
        ScanDiagnostic::KindColumnMatchesNothing {
            document,
            section,
            reference_column,
            kind_column,
            columns,
            ..
        } => (
            root.join(document),
            format!(
                "declaration '{declaration}' reads column '{reference_column}' but the table \
                 under '{section}' in {document} has no '{kind_column}' kind column — the \
                 columns it has are {}. Its references are checked against the union of \
                 targets only",
                quoted_list(columns)
            ),
        ),
        ScanDiagnostic::IdOutsideIdColumn {
            document,
            id,
            id_columns,
            columns,
            ..
        } => (
            root.join(document),
            if columns.is_empty() {
                format!(
                    "'{id}' is in a row or line of {document} that belongs to no table, as after a \
                     blank line, and no table gives that id, so it is in no count of declaration \
                     '{declaration}'. Move it into the table with the id column(s) {}",
                    declared_list(id_columns)
                )
            } else {
                format!(
                    "'{id}' is in a table of {document} that has none of the id column(s) {} of \
                     declaration '{declaration}' — the columns it has are {} — and no table that \
                     has one gives that id, so the row is in no count. Name the column as \
                     declared, or correct the id if it is a reference",
                    declared_list(id_columns),
                    quoted_list(columns)
                )
            },
        ),
    }
}

#[cfg(test)]
mod props_metamorphic {
    use proptest::prelude::*;

    /// Cells built from the tokens the two opt-in normalizations rewrite —
    /// parentheses and `..` ranges — so chained and nested forms are reached.
    fn cellish() -> impl Strategy<Value = String> {
        let tok = prop_oneof![
            Just("(".to_string()),
            Just(")".to_string()),
            Just("..".to_string()),
            Just(", ".to_string()),
            "FR-[0-9]{3}".prop_map(|s| s),
            "[a-z]{1,3}".prop_map(|s| s),
        ];
        proptest::collection::vec(tok, 0..10).prop_map(|v| v.concat())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3000))]

        /// FR-049, CR-069, Property: cell normalization is idempotent
        /// under every combination of the two opt-in flags. Its counterexample
        /// before the fixpoint loop was the chained range
        /// `FR-375..FR-432..FR-432`, which left a `..` the pattern rejects.
        #[test]
        fn tc892_reference_cell_normalization_is_idempotent(
            s in cellish(),
            strip in any::<bool>(),
            expand in any::<bool>(),
        ) {
            let once = super::normalize_reference_cell(&s, strip, expand);
            prop_assert_eq!(
                super::normalize_reference_cell(&once, strip, expand),
                once.clone(),
                "input={:?} strip={} expand={}", s, strip, expand
            );
        }

        /// FR-049, CR-069, Property: with both flags off the cell is
        /// returned unchanged — normalization is opt-in (CR-015), so the
        /// no-declaration path must be the identity.
        #[test]
        fn tc892_no_flags_is_the_identity(s in cellish()) {
            prop_assert_eq!(super::normalize_reference_cell(&s, false, false), s.clone());
        }
    }
}

#[cfg(test)]
mod ac63_id_column_order {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use ix_trace_rs::trace;

    use super::ScannedRow;
    use crate::traceability::IdColumns;

    /// `cells` is a `BTreeMap` (key order), and a coverage report sorts minted
    /// ids, so only the row itself can show column order.
    #[trace("FR-050-AC-63")]
    #[test]
    fn ids_run_in_column_order_not_declaration_or_lexical_order() {
        let row = ScannedRow {
            path: PathBuf::from("t.md"),
            cells: BTreeMap::from([
                ("Alpha".to_string(), "T-1".to_string()),
                ("Zeta".to_string(), "T-9".to_string()),
            ]),
            // Table order is the reverse of key order and of id order.
            columns: vec!["Zeta".to_string(), "Alpha".to_string()],
            section: 0,
            line: 1,
        };
        let declared = IdColumns::new(vec!["Alpha".to_string(), "Zeta".to_string()]);
        assert_eq!(row.ids(&declared), ["T-9", "T-1"]);
    }
}

#[cfg(test)]
mod cr110_scanned_table {
    use std::path::Path;

    use ix_trace_rs::trace;

    use super::{document_headings, tables_of, ScannedTable};
    use crate::traceability::SectionNames;

    fn parse(body: &str) -> crate::ast::QuireDocument {
        crate::parser::parse_document(body)
    }

    #[trace("FR-050-AC-35")]
    // every matched section holding NO table is a silent
    // zero, and one among others is not (CR-120). #272's widening made three
    // repositories match a table-less heading and LOSE their
    // `section-matches-nothing` while still minting zero — one of them
    // reporting a perfect 33/33 `minting.section_hit_rate` with no minting
    // diagnostic at all, which is the shape CR-117 landed one hour earlier to
    // end.
    #[test]
    fn tc1041_a_matched_heading_with_no_table_is_not_silence() {
        let path = Path::new("spec/tests.md");

        // The regressed shape, taken from `agent-duncan/spec/tests.md`: the
        // declared heading is THERE and neither it nor a sub-heading holds a
        // table.
        let doc = parse(
            "---\nid: TM-001\ntype: TestMatrix\n---\n\n\
             ## Integration Test Matrix\n\n### External Service Integrations\n\nNone.\n",
        );
        let found = tables_of(&doc, path, &SectionNames::from("Integration Test Matrix"));
        assert_eq!(
            found,
            vec![("Integration Test Matrix".to_string(), ScannedTable::NoTable)],
            "the section is found and holds no table — neither sibling \
             diagnostic can fire on this, which is why it needs its own"
        );
        // NOT empty: `section-matches-nothing` is therefore unreachable here.
        assert!(
            !found.is_empty(),
            "a matched-but-table-less section must not read as a missing one, \
             or the silent zero comes back"
        );
        // And no table means no headers, so `id-column-matches-nothing` has
        // nothing to read either. Both siblings stand down; the document mints
        // nothing. That is the whole of the defect.
        assert!(
            !found
                .iter()
                .any(|(_, t)| matches!(t, ScannedTable::Table { .. })),
            "no table means no headers to check an id column against"
        );

        // One table-less section AMONG OTHERS is ordinary — a parent heading
        // whose rows live below it — and must stay unreported, or every nested
        // matrix in the ecosystem grows a finding.
        let nested = parse(
            "---\nid: TM-001\ntype: TestMatrix\n---\n\n\
             ## Suites\n\nProse.\n\n## Test Case Summary\n\n\
             | Test ID |\n|---|\n| TC-001 |\n",
        );
        let both = tables_of(
            &nested,
            path,
            &SectionNames::new(vec!["Suites".to_string(), "Test Case Summary".to_string()]),
        );
        assert!(
            both.iter()
                .any(|(_, t)| matches!(t, ScannedTable::Table { .. })),
            "a document that mints from ANY matched section is not a silent \
             zero, whatever its other headings hold"
        );
    }

    #[trace("FR-050-AC-33")]
    // the three ways a scan produces no rows are three
    // ANSWERS, not one empty `Vec` (CR-117). `rows_of` collapsed them, so a
    // heading one word off and a matrix with no rows were the same fact
    // downstream — which is why stranded ids reported as a smaller
    // denominator and nothing else.
    #[test]
    fn tc1033_the_scan_says_which_way_it_found_nothing() {
        let path = Path::new("spec/tests.md");

        // A heading the document does not have — and the near misses named,
        // because the actionable half of the finding is the list to compare
        // against. Since CR-118 "no such section" is an empty result rather
        // than a variant: with several declared names, not-found is a fact
        // about the declaration and not about one of them.
        let doc = parse(
            "---\nid: TM-001\ntype: TestMatrix\n---\n\n## Overview\n\nProse.\n\n\
             ## Test Cases\n\n| Test ID |\n|---|\n| TC-001 |\n",
        );
        assert!(
            tables_of(&doc, path, &SectionNames::from("Test Case Summary")).is_empty(),
            "a missing section must not read as a missing table"
        );
        assert_eq!(document_headings(&doc), vec!["Overview", "Test Cases"]);

        // The section is there and holds no table: an empty matrix, which is a
        // repository with no tests yet rather than a declaration defect.
        assert_eq!(
            tables_of(&doc, path, &SectionNames::from("Overview")),
            vec![("Overview".to_string(), ScannedTable::NoTable)],
            "prose under the declared heading is not a missing heading"
        );

        // The table, with its HEADERS alongside its rows. A zero-row table has
        // no `ScannedRow` to read a header off, so a caller checking an
        // `id_column` against the rows alone cannot see the column at all.
        let found = tables_of(&doc, path, &SectionNames::from("Test Cases"));
        let [(heading, ScannedTable::Table { headers, rows, .. })] = found.as_slice() else {
            panic!("the declared table must be read: {found:?}");
        };
        assert_eq!(heading, "Test Cases");
        assert_eq!(headers, &vec!["Test ID".to_string()]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].cell("test id"), Some("TC-001"));

        let empty = parse(
            "---\nid: TM-001\ntype: TestMatrix\n---\n\n## Test Cases\n\n\
             | Test ID | Status |\n|---|---|\n",
        );
        let found = tables_of(&empty, path, &SectionNames::from("Test Cases"));
        let [(_, ScannedTable::Table { headers, rows, .. })] = found.as_slice() else {
            panic!("a header row with no data rows is still a table: {found:?}");
        };
        assert_eq!(headers, &vec!["Test ID".to_string(), "Status".to_string()]);
        assert!(rows.is_empty());
    }

    #[trace("FR-050-AC-33")]
    // headings are deduped and kept in document order:
    // a document repeating `### Notes` under six parents would spend the whole
    // message saying so, and the reader is scanning for one near miss.
    #[test]
    fn tc1033_the_heading_list_is_deduped_in_document_order() {
        let doc = parse(
            "---\nid: TM-001\ntype: TestMatrix\n---\n\n## Alpha\n\n### Notes\n\n\
             ## Beta\n\n### Notes\n\n## Alpha\n",
        );
        assert!(tables_of(&doc, Path::new("x.md"), &SectionNames::from("Missing")).is_empty());
        assert_eq!(document_headings(&doc), vec!["Alpha", "Notes", "Beta"]);
    }

    #[trace("FR-050-AC-34")]
    // every section a declaration names contributes its (CR-118)
    // own table, in DOCUMENT order rather than in the order the module happened
    // to list its headings — the row order in a payload is a property of the
    // document (NFR-006).
    #[test]
    fn tc1037_every_named_section_contributes_in_document_order() {
        let doc = parse(
            "---\nid: TM-001\ntype: TestMatrix\n---\n\n\
             ## Test Case Summary\n\n| Test ID |\n|---|\n| TC-001 |\n\n\
             ## Edge Cases\n\n| Test ID |\n|---|\n| TC-002 |\n\n\
             ## Test Case Summary (plugin scope)\n\n| Test ID |\n|---|\n| TC-003 |\n",
        );
        let path = Path::new("spec/tests.md");
        // Declared LAST-first, and matched by a pattern and by a name.
        let declared = SectionNames::new(vec!["Edge Cases".to_string(), "*Summary*".to_string()]);
        let rows = super::rows_of(&doc, path, &declared);
        assert_eq!(
            rows.iter()
                .filter_map(|r| r.cell("Test ID"))
                .collect::<Vec<_>>(),
            vec!["TC-001", "TC-002", "TC-003"],
            "document order, not declaration order"
        );
        assert_eq!(
            tables_of(&doc, path, &declared)
                .iter()
                .map(|(h, _)| h.as_str())
                .collect::<Vec<_>>(),
            vec![
                "Test Case Summary",
                "Edge Cases",
                "Test Case Summary (plugin scope)"
            ]
        );
    }
}

#[cfg(test)]
mod cr069_regressions {
    /// regression (FR-049, CR-069) — the generator's minimized witness.
    /// A chained range expanded only its leftmost pair and left a `..` behind,
    /// which the declaration's pattern then rejects — so a cell the engine could
    /// have read reported as a dangling trace reference instead.
    #[test]
    fn tc892_chained_ranges_expand_completely() {
        let out = super::normalize_reference_cell("FR-001..FR-003..FR-005", false, true);
        assert_eq!(out, "FR-001, FR-002, FR-003, FR-004, FR-005");
        assert!(!out.contains(".."), "no range marker may survive: {out}");

        // A nested annotation leaves a stray `)`: the annotation regex is not
        // nesting-aware, so `((note))` matches `((note)` and the outer `)`
        // survives. Recorded as it is rather than asserted away — the residual
        // carries no id, so it cannot mint a false reference, and making the
        // stripper nesting-aware is a separate decision with its own blast
        // radius. What CR-069 fixes is that the result is now a **fixpoint**:
        // a second pass changes nothing.
        let once = super::normalize_reference_cell("TC-001 ((note))", true, false);
        assert_eq!(once, "TC-001  )");
        assert_eq!(
            super::normalize_reference_cell(&once, true, false),
            once,
            "whatever it leaves behind must be stable"
        );
    }
}

#[cfg(test)]
mod cr135_archetype_matches_nothing {
    use ix_trace_rs::trace;

    use super::{scan, DeclaredScope, ExcludeSet, ScanContext, ScanDiagnostic};
    use crate::corpus::spec::Spec;
    use crate::traceability::IdColumns;
    use crate::traceability::SectionNames;

    #[trace("FR-050-AC-36")]
    // a declared archetype no document has survives
    // `into_diagnostics`: there is no model-wide gate left to drop it.
    #[test]
    fn tc1048_a_missing_archetype_is_not_suppressed_by_another_declarations_success() {
        // THE DEFECT, stated as a unit: this took `minted_anything: bool` and,
        // when anything in the model had minted, dropped every one of these
        // before returning. So a repository with no TestMatrix reported
        // `groups` holding only `acceptance-criterion` — the whole `test-case`
        // target missing from the payload rather than present and zero — and
        // said nothing, because the criteria declaration had minted.
        //
        // A missing denominator is not a low score, it is NO score, and the two
        // were indistinguishable on every surface the engine emits.
        let mut ctx = ScanContext::default();
        ctx.note(
            "test-case",
            ScanDiagnostic::ArchetypeMatchesNothing {
                archetype: "TestMatrix".to_string(),
            },
        );
        let out = ctx.into_diagnostics();
        assert_eq!(out.len(), 1, "the finding survives: {out:?}");
        assert!(matches!(
            out[0].1,
            ScanDiagnostic::ArchetypeMatchesNothing { .. }
        ));
        assert_eq!(out[0].0, "test-case", "it names the declaration");
    }

    #[trace("FR-050-AC-36")]
    // only a TRACE TARGET reports a missing archetype; a
    // reference declaration, whose section is legitimately optional, does not.
    #[test]
    fn tc1049_a_reference_declaration_absence_is_not_a_finding() {
        // Without this the rule fires on every repository for every archetype
        // it has no document of. Measured across 245 of them, ungated and
        // unnarrowed: 741 findings, of which `inspection` and `suite` are 484 —
        // they fire on 242 repositories each because almost nobody writes
        // `suites.md` or `inspections.md`. That is a declaration-side fact
        // (`agent-ix/spec-artifacts-process#75`), and the narrowing here is the
        // SAME `mints` distinction that keeps `section-matches-nothing` off
        // healthy repositories rather than a second rule invented for it.
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        std::fs::create_dir_all(root.join("spec")).expect("spec dir");
        let spec = Spec::from_path(root);
        let empty = ExcludeSet::default();
        let sections = SectionNames::from("Test Case Summary");

        let mut target = ScanContext::default();
        scan(
            &spec,
            root,
            DeclaredScope {
                name: "test-case",
                archetype: "TestMatrix",
                exclude: &empty,
                model_exclude: &empty,
                mints: Some(&IdColumns::from("Test ID")),
                status_column: None,
                kind_column: None,
                target_required: true,
            },
            &sections,
            &mut target,
        );
        assert_eq!(
            target.into_diagnostics().len(),
            1,
            "a trace target that selected no document is reported"
        );

        let mut reference = ScanContext::default();
        scan(
            &spec,
            root,
            DeclaredScope {
                name: "nfr-verification",
                archetype: "NFR",
                exclude: &empty,
                model_exclude: &empty,
                mints: None,
                status_column: None,
                kind_column: None,
                target_required: false,
            },
            &sections,
            &mut reference,
        );
        assert!(
            reference.into_diagnostics().is_empty(),
            "a reference declaration reads an existing column; having no \
             document of that archetype is ordinary, not a finding"
        );
    }

    #[trace("FR-050-AC-41")]
    // `required: false` must suppress only missing-target findings. It does
    // not skip documents or excuse a present table with a broken id column.
    #[test]
    fn tc1076_optional_trace_target_suppresses_only_absent_target_shapes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let spec_dir = root.join("spec");
        std::fs::create_dir_all(&spec_dir).expect("spec dir");
        let empty = ExcludeSet::default();
        let sections = SectionNames::from("Acceptance Criteria");
        let id = IdColumns::from("ID");
        let scope = |required| DeclaredScope {
            name: "acceptance-criterion",
            archetype: "FR",
            exclude: &empty,
            model_exclude: &empty,
            mints: Some(&id),
            status_column: None,
            kind_column: None,
            target_required: required,
        };

        // With no archetype documents an optional target is ordinary, but
        // flipping the same declaration to required restores its finding.
        let no_archetypes = Spec::from_path(root);
        let mut optional_missing_archetype = ScanContext::default();
        let rows = scan(
            &no_archetypes,
            root,
            scope(false),
            &sections,
            &mut optional_missing_archetype,
        );
        assert!(rows.is_empty());
        assert_eq!(optional_missing_archetype.census().selected, 0);
        assert!(optional_missing_archetype.into_diagnostics().is_empty());

        let mut required_missing_archetype = ScanContext::default();
        scan(
            &no_archetypes,
            root,
            scope(true),
            &sections,
            &mut required_missing_archetype,
        );
        let diagnostics = required_missing_archetype.into_diagnostics();
        assert_eq!(diagnostics.len(), 1);
        assert!(matches!(
            diagnostics[0].1,
            ScanDiagnostic::ArchetypeMatchesNothing { .. }
        ));

        // A matching document without the section is absent from the optional
        // target's denominator and does not produce a section diagnostic.
        std::fs::write(
            spec_dir.join("FR-001.md"),
            "---\nid: FR-001\ntype: FR\n---\n\n## Summary\nText.\n",
        )
        .expect("write FR without target section");
        let missing_section = Spec::from_path(root);
        let mut optional_missing_section = ScanContext::default();
        let rows = scan(
            &missing_section,
            root,
            scope(false),
            &sections,
            &mut optional_missing_section,
        );
        assert!(rows.is_empty());
        assert_eq!(optional_missing_section.census().selected, 0);
        assert!(optional_missing_section.into_diagnostics().is_empty());

        // A present section is still scanned: a wrong id column is diagnosed
        // and its row remains available to the caller.
        std::fs::write(
            spec_dir.join("FR-001.md"),
            "---\nid: FR-001\ntype: FR\n---\n\n## Acceptance Criteria\n\n| Criteria | Verification |\n|---|---|\n| It works. | Test |\n",
        )
        .expect("write FR with malformed target table");
        let present_table = Spec::from_path(root);
        let mut optional_broken_column = ScanContext::default();
        let rows = scan(
            &present_table,
            root,
            scope(false),
            &sections,
            &mut optional_broken_column,
        );
        assert_eq!(rows.len(), 1, "the table still mints its row");
        assert_eq!(optional_broken_column.census().selected, 1);
        assert_eq!(optional_broken_column.census().section_found, 1);
        let diagnostics = optional_broken_column.into_diagnostics();
        assert_eq!(diagnostics.len(), 1);
        assert!(matches!(
            diagnostics[0].1,
            ScanDiagnostic::IdColumnMatchesNothing { .. }
        ));
    }
}

#[cfg(test)]
mod plat199_multi_segment_ranges {
    /// PLAT-199: ranges over multi-segment ids expand, in the long form and in
    /// the documented short form, so range-interior ids resolve to a row.
    #[test]
    fn multi_segment_ranges_expand() {
        let n = |cell: &str| super::normalize_reference_cell(cell, false, true);
        assert_eq!(
            n("IT-002-SC-01..IT-002-SC-06, FR-003-AC-5"),
            "IT-002-SC-01, IT-002-SC-02, IT-002-SC-03, IT-002-SC-04, IT-002-SC-05, IT-002-SC-06, FR-003-AC-5"
        );
        assert_eq!(
            n("IT-002-SC-01..06"),
            "IT-002-SC-01, IT-002-SC-02, IT-002-SC-03, IT-002-SC-04, IT-002-SC-05, IT-002-SC-06"
        );
        assert_eq!(n("FR-012-AC-1..3"), "FR-012-AC-1, FR-012-AC-2, FR-012-AC-3");
        assert_eq!(n("FR-001..FR-003"), "FR-001, FR-002, FR-003");
        assert_eq!(n("FR-001..3"), "FR-001, FR-002, FR-003");
        // Not coherent ranges: left for the pattern to reject.
        assert_eq!(n("FR-012-AC-1..NFR-012-AC-3"), "FR-012-AC-1..NFR-012-AC-3");
        assert_eq!(n("FR-012-AC-1..FR-013-AC-3"), "FR-012-AC-1..FR-013-AC-3");
        assert_eq!(n("FR-003..FR-001"), "FR-003..FR-001");
    }
}
