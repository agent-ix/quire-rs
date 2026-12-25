//! Declarative coverage computation (FR-050).
//!
//! The FR→AC→TC→test reconciliation the `gap-analysis` workflow performs by
//! grepping, computed generically: the engine knows nothing of "FR", "AC", or
//! "TC". Everything it reconciles — which documents mint trace ids, which rows
//! reference them, what a status value means — comes from the module-declared
//! traceability model ([`crate::traceability`]), so a module with an entirely
//! different vocabulary gets the same rollup with no engine change.
//!
//! **Data, not judgment.** The report states what is backed, what is not, and
//! what does not reconcile. Verdict policy (PASS / CONDITIONAL / FAIL), review
//! gating, and SpecReview authoring stay in the consuming workflow
//! (FR-050-CON-1).
//!
//! Inputs are the corpus, the registry, and local source trees: no network or
//! service I/O, and no execution of the code the symbols came from
//! (FR-050-CON-2, FR-051-CON-1).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use crate::corpus::declared_tables;
use crate::corpus::spec::Spec;
use crate::grammar::GroundingCounts;
use crate::metric::{Metric, MetricShape};
use crate::obligation::Obligation;
use crate::registry::Registry;
use crate::symbols::trace::{BindingCensus, SymbolGraph, UnmatchedTag};
use crate::traceability::{TraceTargetEvidence, TraceabilityModel};

mod binding_diagnostics;
mod declarations;
mod diagnostics;
mod qualified;
mod reconcile;
mod row_binding;

use declarations::criteria_counts;
use diagnostics::{catch_all_documents, hollow_denominators, repeated_key_diagnostics};
use reconcile::reconcile;

/// Why a coverage run produced no report.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoverageError {
    /// No active module declares a `traceability:` model, so there is nothing
    /// to reconcile against — a distinct diagnostic, never an empty report
    /// (FR-050-AC-9).
    #[error(
        "no active module declares a `traceability:` model; coverage needs one \
         (declare trace targets, document references, and a status vocabulary \
         in the module manifest)"
    )]
    ModelUndeclared,
    /// Declarations of the selected modules were dropped at load, so the
    /// merged model is not the one the modules declared. Computing over it
    /// would read as a complete answer; the run names each dropped
    /// declaration instead and produces no report.
    #[error(transparent)]
    DeclarationsDropped(#[from] crate::traceability::DroppedDeclarations),
    /// The tree holds source in a language this build has no symbol adapter
    /// for (FR-050-AC-59). Every count would omit those files and read as
    /// "unbacked", so the run refuses rather than report them.
    #[error(transparent)]
    ExtractionUnavailable(#[from] crate::symbols::ExtractionUnavailable),
}

/// Whether an evidence-backed coverage projection is being used to build a
/// design matrix that reports dropped required relations per relation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceCoverageMode {
    /// Require every traceability declaration to have loaded.
    Strict,
    /// Permit only dropped required relations, so the design matrix can report
    /// those relations while retaining rows from valid declarations.
    DesignMatrix,
}

/// A declared reference row whose trace target has no backing `verifies`
/// relation from any source symbol (FR-050-AC-3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnbackedRow {
    /// The declaration that produced the row.
    pub reference: String,
    /// Document the row lives in, relative to the scope root.
    pub document: String,
    /// The row's own id, when the declaration names a `row_id_column`.
    pub row_id: Option<String>,
    /// Trace ids the row is answerable for — its own id plus the ids it
    /// references — none of which any symbol backs.
    pub target_ids: Vec<String>,
    /// 1-based document line of the matrix row (#210). Optional on the wire so
    /// a payload from an engine predating the field still deserializes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// The row's status is planned, blocked or parked, so a strict run does
    /// not count it (FR-050-AC-64). Omitted on every other record.
    #[serde(default, skip_serializing_if = "crate::symbol_table::is_false")]
    pub strict_exempt: bool,
    /// The row's exact target carries an owner-recognized waiver on the
    /// retained-evidence path (FR-078-AC-8). The row stays unbacked; only a
    /// strict run whose policy accepts waivers leaves it out of the verdict.
    #[serde(default, skip_serializing_if = "crate::symbol_table::is_false")]
    pub waived: bool,
}

/// An explicitly retired declaration retained as historical identity.
///
/// The deciding authored value is module-classified; the complete parsed cells
/// retain the original statement and withdrawal reason without interpreting them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetiredRow {
    /// The reference declaration that retired the row, or the obligation
    /// source when the row's own method retired it (FR-050-AC-75).
    pub reference: String,
    pub document: String,
    pub row_id: Option<String>,
    pub target_ids: Vec<String>,
    /// 1-based authored row line.
    pub line: usize,
    /// Column whose value explicitly retires this row.
    pub column: String,
    /// Untruncated authored deciding value.
    pub value: String,
    /// All parsed authored cells, including the statement and retirement reason.
    pub cells: BTreeMap<String, String>,
}

/// A row whose status classes as `complete` while nothing backs it
/// (FR-050-AC-4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusLie {
    pub reference: String,
    pub document: String,
    pub row_id: Option<String>,
    /// The authored status value.
    pub status: String,
    pub target_ids: Vec<String>,
    /// 1-based document line of the matrix row (#210).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

/// A reference whose selected status column did not match a status-shaped
/// table header (FR-050-AC-76).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedStatusAssessment {
    /// Name of the document reference declaration.
    pub reference: String,
    /// Scope-relative path of the assessed document.
    pub document: String,
    /// Authored heading of the matched reference section.
    pub section: String,
    /// One-based line of the table header, including frontmatter.
    pub line: usize,
    /// Status column selected by the reference or the model default.
    pub status_column: String,
    /// Configuration path of the selected status column.
    pub configuration_path: String,
    /// Observed table headers in authored order.
    pub columns: Vec<String>,
}

/// An unbacked row whose declared verification method mints no source symbol
/// (FR-050-AC-16, CR-041) — an eval, an inspection, a demonstration.
///
/// Reported separately from a status lie, because a lie is a row claiming
/// evidence it does not have, and this is a row whose own declared method makes
/// a source tag impossible. Which methods those are is module-declared; the
/// engine has no opinion about which verification produces code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoSymbolRow {
    pub reference: String,
    pub document: String,
    pub row_id: Option<String>,
    /// The declared test-type value that exempts the row.
    pub test_type: String,
    pub target_ids: Vec<String>,
    /// 1-based document line of the matrix row (#210).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

/// A reference row whose authored status classes outside the module's declared
/// status vocabulary (FR-050-AC-21, CR-083).
///
/// [`crate::traceability::StatusClass::Unknown`] is reported rather than
/// discarded. It remains separate from a status lie because the model supplies
/// no class to evaluate (CR-083).
///
/// This is a **vocabulary-drift backstop**, not a verdict on the row. It carries
/// the authored string verbatim so the reader can see which value drifted; the
/// class is deliberately absent, because "no class" is the whole finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndeclaredStatus {
    pub reference: String,
    pub document: String,
    pub row_id: Option<String>,
    /// The authored status value, verbatim.
    pub status: String,
    /// 1-based document line of the matrix row (#210). Two byte-identical
    /// duplicate rows still collapse to ONE record (CR-086); the record
    /// carries the first duplicate's line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

/// A source symbol whose trace tag resolves to no declared target and no
/// declared reference row (FR-050-AC-5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UntrackedSymbol {
    pub path: String,
    pub symbol: String,
    pub trace_id: String,
    /// 1-based declaration line of the tagged symbol (#210).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

/// One `implements` edge as the JSON contract carries it (FR-062).
///
/// Deliberately separate from `untracked_symbols` and from the backed set. This
/// is **scope**, not evidence — which requirement a production symbol is about —
/// and a consumer that folded it into either would let unverified code claim
/// coverage, the backdoor CR-061 closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImplementsRecord {
    pub path: String,
    pub symbol: String,
    /// The requirement this code implements.
    pub trace_id: String,
    /// Name of the declared marker form that bound it.
    pub form: String,
}

/// One binding symbol of a shared trace id (FR-050-AC-23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedTraceSymbol {
    pub path: String,
    pub symbol: String,
}

/// A trace id bound by more than one distinct source symbol (FR-050-AC-23,
/// CR-087).
///
/// The policy this reports on: **one test-case id names one source symbol.**
/// A row backed by N symbols is satisfied by any one of them, so the row can
/// stay green while N−1 of its tests rot or are deleted — the id has stopped
/// naming which evidence backs the row. A release shipped two instances
/// (TC-943 ×2, TC-944 ×2) and no surface reported either.
///
/// **Scoped to ids that are row ids of status-carrying rows** — the rows whose
/// green can rot. An id whose rows carry no status (an acceptance criterion
/// verified by several tests, e.g. FR-050-AC-21 by TC-941 *and* TC-942) is
/// legitimately N:1 and never reported; measured unscoped over this repository
/// the list held 100+ such records, which is a rule misreading correct data,
/// not a corpus defect.
///
/// Like `undeclared_statuses` (CR-083), this is a **report list, not a gate**:
/// it does not affect `totals` and `--strict` does not gate on it in this
/// revision — advisory-first, promotion is a separate measured decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedTraceId {
    /// The trace id, exactly as the binding forms yield it.
    pub trace_id: String,
    /// The distinct binding symbols, ordered by `(path, symbol)`. Always at
    /// least two — a uniquely bound id mints no record.
    pub symbols: Vec<SharedTraceSymbol>,
}

/// Backed/total trace-target counts for one minting document (FR-050-AC-6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCounts {
    /// The minting document, relative to the scope root.
    pub document: String,
    /// Declared target kind the ids belong to.
    pub target: String,
    pub backed: usize,
    pub total: usize,
    /// Historical targets excluded from the live denominator.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub retired: usize,
}

/// One target row the active model minted, with the state needed to open and
/// partition it (FR-050-AC-38, #361).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MintedTargetRecord {
    pub id: String,
    pub target: String,
    pub document: String,
    pub line: usize,
    /// Parent id read from the row's declared `parent_id_column`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// Declared parent target kind, present with `parent_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_target: Option<String>,
    pub backed: bool,
    /// Explicit historical retirement; never substitutes for source backing.
    #[serde(default, skip_serializing_if = "crate::symbol_table::is_false")]
    pub retired: bool,
}

/// One parent's rows grouped by a child target (SWM-247).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParentedTargetGroup {
    /// Target that minted the parent identity.
    pub parent_target: String,
    /// Parent identity, e.g. a rule id.
    pub parent_id: String,
    /// Parent document relative to the scope root.
    pub parent_document: String,
    /// Child target whose rows refer to this parent.
    pub child_target: String,
    /// Sorted ids of child rows; empty when no child refers to the parent.
    pub child_ids: Vec<String>,
}

/// Property-shape counts for one document's binding criteria (FR-050-AC-13,
/// CR-028), summarizing what [`crate::grammar::property`] classified.
///
/// A count is data, not a verdict (FR-050-CON-1): a low `property_shaped`
/// share is a description of a corpus, never a failing one — CR-020 already
/// recorded that criteria validated by demonstration legitimately score low.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CriteriaCounts {
    /// The document the criteria live in, relative to the scope root.
    pub document: String,
    /// The archetype the document resolved to.
    pub archetype: String,
    /// Binding criteria seen in the document.
    pub criteria: usize,
    /// Criteria a downstream generator can extract a property from.
    pub property_shaped: usize,
    /// Extractable criteria carrying a shape that names what property to write
    /// — everything but the `universal` catch-all (FR-050-AC-28, CR-095).
    ///
    /// Zero — and so absent — for a document whose every extractable criterion
    /// is `universal`, which keeps FR-050-AC-7 byte-identity for a report from
    /// an engine predating the field.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub specific_shaped: usize,
    /// Criteria per property-shape label. `BTreeMap` keeps the histogram
    /// deterministic (NFR-006).
    pub by_property: BTreeMap<String, usize>,
    /// Span-grounding per shape (FR-050-AC-28, CR-095): of each shape's
    /// records, how many carry `domain` / `precondition` / `oracle`.
    ///
    /// The shapes that say the most carried the least: 65 of 67 specific-shape
    /// non-`example` records had zero spans, so `spec-correctness` could not be
    /// driven from the very records that named a property worth writing.
    /// Empty — and so absent — for a document binding no criteria.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub grounding: BTreeMap<String, GroundingCounts>,
    /// One extractable criterion the classifier gave the `universal` catch-all
    /// — a place to look (#261).
    ///
    /// Present only when this document has extractable criteria and a specific
    /// shape for NONE of them, which is also the only time the
    /// `catch-all-universal` diagnostic reads it. Absent otherwise, so a
    /// document with any specifically-shaped criterion keeps the bytes an
    /// engine predating the field emitted (FR-050-AC-7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catch_all_example: Option<CatchAllCriterion>,
}

/// Where one `universal`-shaped criterion is (#261).
///
/// `coverage.specific_shaped` is a ratio over a corpus and names no criterion,
/// so a reader watching it fall has every spec file to search. This is the
/// lowest-lined criterion of the document that has no specifically-shaped one,
/// which makes the number openable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatchAllCriterion {
    /// The criterion's own id, when the table declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_id: Option<String>,
    /// 1-based document line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

/// Bundle-wide totals; the backed/total pair equals the sum over
/// [`CoverageReport::groups`], the criteria pair the sum over
/// [`CoverageReport::criteria`].
///
/// The two CR-028 counts are an **all-or-nothing pair**: both are `Some` for a
/// corpus binding any criteria and both are `None` for a corpus binding none.
/// `None` is what keeps FR-050-AC-13's byte-identity — the keys are absent, so
/// a no-criteria report is byte-for-byte what an engine predating the fields
/// would have written. They are `Option` rather than a skipped zero because a
/// corpus with criteria and no property-shaped ones must still emit
/// `property_shaped: 0`: the primary consumer reads this payload as JSON, and
/// an absent key there makes the extraction ratio `NaN` in exactly the case
/// most worth reporting on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageTotals {
    pub backed: usize,
    pub total: usize,
    /// Historical targets excluded from the live denominator.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub retired: usize,
    /// Unbacked rows exempt from the strict verdict because their status is
    /// planned, blocked or parked (FR-050-AC-65). Omitted when zero.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub strict_exempt_unbacked: usize,
    /// Binding criteria across the corpus (CR-028), or `None` when the corpus
    /// binds none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criteria: Option<usize>,
    /// Criteria a generator can extract a property from (CR-028), or `None`
    /// when the corpus binds no criteria at all. Zero is a real value here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property_shaped: Option<usize>,
    /// Extractable criteria carrying a shape that names what property to write
    /// (FR-050-AC-28, CR-095). `None` alongside the other two, for the same
    /// reason.
    ///
    /// **The honest half of the headline.** `515/951 extractable (54%)` reads
    /// as "half this specification is property-testable"; 440 of those 515 were
    /// the `universal` catch-all, and the figure for "the classifier said what
    /// property to write" was 78/951 — 8%. Both true, one misleading, and a
    /// summary line carrying only the first is the one a reader repeats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specific_shaped: Option<usize>,
}

/// The machine-readable coverage report. Every collection is deterministically
/// ordered, so repeated runs over identical inputs serialize byte-identically
/// (FR-050-AC-7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageReport {
    pub unbacked_rows: Vec<UnbackedRow>,
    pub status_lies: Vec<StatusLie>,
    /// Status column near misses in scan diagnostic order (FR-050-AC-76).
    /// Omitted when there are no skipped assessments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_status_assessments: Vec<SkippedStatusAssessment>,
    /// Explicitly retired declarations retained outside live evidence gaps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retired_rows: Vec<RetiredRow>,
    /// Unbacked rows exempted from `status_lies` by their declared method
    /// (CR-041). Empty — and so absent from the JSON — for a module declaring
    /// no `no_source_symbol` vocabulary, which keeps FR-050-AC-7 byte-identity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub no_symbol_rows: Vec<NoSymbolRow>,
    /// Rows whose status value the model classes as nothing (CR-083). Empty —
    /// and so absent from the JSON — for a corpus whose every status value is
    /// declared, which keeps FR-050-AC-7 byte-identity for every module and
    /// repository already conformant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undeclared_statuses: Vec<UndeclaredStatus>,
    pub untracked_symbols: Vec<UntrackedSymbol>,
    /// Trace ids bound by more than one distinct source symbol (FR-050-AC-23,
    /// CR-087). Empty — and so absent from the JSON — for a corpus whose every
    /// id is uniquely bound, which keeps FR-050-AC-7 byte-identity for every
    /// repository already conformant. Does not affect `totals`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_trace_ids: Vec<SharedTraceId>,
    pub groups: Vec<GroupCounts>,
    /// Row-level identity behind `groups` and `totals` (#361). Omitted only
    /// when the model minted no rows, preserving the additive v1 contract.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minted_targets: Vec<MintedTargetRecord>,
    /// Parent-target groups, including parents with zero child rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parented_target_groups: Vec<ParentedTargetGroup>,
    /// Per-document property-shape counts (CR-028). Empty for a corpus whose
    /// documents bind no criteria, so such a report serializes exactly as it
    /// did before the field existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub criteria: Vec<CriteriaCounts>,
    /// Declarations that scanned nothing, and why (CR-054). Empty — and so
    /// absent from the JSON — for a model whose every declaration selected
    /// something, which keeps FR-050-AC-7 byte-identity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<CoverageDiagnostic>,
    /// Every stable reason token this engine can emit in [`Self::diagnostics`].
    /// Published with the payload so fixture inventories can compare against
    /// the engine contract instead of scanning Rust source (#300).
    #[serde(default)]
    pub diagnostic_reason_registry: Vec<String>,
    /// Derived obligation records (FR-053), ordered by source then document
    /// then row. Empty — and so absent from the JSON — for a model declaring no
    /// `obligations:` sources, which keeps FR-050-AC-7 byte-identity for every
    /// module that has not adopted them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub obligations: Vec<Obligation>,
    /// The requirement → criteria → binders coverage matrix (CR-187,
    /// FR-050-AC-47..51): the derived obligation population, grouped by its
    /// own `document` field, each criterion carrying its binding test symbols
    /// and a computed static `status`. Unlike every list above, its
    /// population is the **obligation set**, not the trace-target set — a
    /// minted `test-case`/`suite`/`inspection` row with no corresponding
    /// obligation contributes no entry here.
    ///
    /// Empty — and so absent from the JSON — for a module declaring no
    /// `obligations:` source, which is also when [`Self::obligations`] is
    /// empty (FR-055-CON-3): the two fields are all-or-nothing together.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coverage_matrix: Vec<CoverageMatrixRequirement>,
    /// Per-act retained-input outcomes, present only in explicit evidence mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_results: Option<Vec<crate::evidence::EvidenceResult>>,
    /// Native typed non-completion causes and partial-row loci in evidence mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory_causes: Option<Vec<crate::evidence::InventoryCauseReport>>,
    /// All retained claims, including non-criterion declared targets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_binders: Option<Vec<crate::evidence::RecordBinder>>,
    /// Requirement → production code (FR-062). Empty — and so absent from the
    /// JSON — for a module declaring no `implements` marker forms, which keeps
    /// FR-050-AC-7 byte-identity for every module that has not adopted them.
    ///
    /// **Carries no weight in `totals`.** Scope is not evidence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub implements: Vec<ImplementsRecord>,
    /// Per-value classification of every declared coverage vocabulary
    /// (FR-059-AC-9, CR-091): owned / excused / unowned, with the deciding
    /// documents. Empty — and so absent from the JSON — for a module declaring
    /// no `vocabulary_coverage`, which keeps FR-050-AC-7 byte-identity for
    /// every module that has not adopted the declaration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vocabulary_coverage: Vec<VocabularyValueRecord>,
    /// The ordered permitted values of each declared carried field, keyed by
    /// its name, read from the `enum` of its key (FR-090). Empty — and so
    /// absent from the JSON — for a module declaring no `carried_fields`, or
    /// whose carried keys have no `enum`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub carried_vocabulary: BTreeMap<String, Vec<String>>,
    /// Source files a declared `source_exclude` glob removed from the symbol
    /// walk (FR-050-AC-24, #215). Zero — and so absent from the JSON — for a
    /// model declaring no `source_exclude`, or one whose globs match nothing,
    /// which keeps FR-050-AC-7 byte-identity for every repository already
    /// conformant. Without it an over-broad glob silently drops legitimate
    /// backing and the report reads as a coverage regression, indistinguishable
    /// from tests that were never written.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub excluded_source_files: usize,
    /// Source files a repository ignore file removed from the symbol walk
    /// (FR-050-AC-69, FR-051-AC-55). Absent, never `0`, when nothing was removed.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ignored_source_files: usize,
    /// What the trace binder looked at and what bound, per language
    /// (FR-050-AC-27, CR-093).
    ///
    /// **Reported unconditionally**, unlike every other list on this report,
    /// and the difference is the point. The rest are defect lists: empty means
    /// nothing to say. This one is the premise the whole report rests on, and a
    /// premise that only appears when it fails is one a reader cannot rely on
    /// when it holds. `1,292 candidates, 0 bound` needs no threshold to be
    /// alarming; `1,292 candidates, 1,290 bound` is a reassurance no previous
    /// version of this payload could give.
    ///
    /// Empty — and so absent — only when the code walk found no evidence symbol
    /// in any language, which is the one case where there is genuinely nothing
    /// to report.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub binding_census: Vec<BindingCensus>,
    /// Row-addressable generic trace ids in evidence-symbol annotation blocks
    /// that no declared form bound on that symbol (FR-050-AC-39, #362).
    /// Omitted when every authored annotation id bound or no such id exists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmatched_tags: Vec<UnmatchedTag>,
    /// Every headline number this report emits, with its unit, population,
    /// method and match count (FR-063-AC-3).
    ///
    /// The generalization of `binding_census`: that field names the one premise
    /// the backed/total ratio happens to rest on, and this makes stating the
    /// premise a property of **every** ratio the payload carries. A percentage
    /// without its match counts cannot be constructed.
    ///
    /// Always present — a report emits at least `coverage.backed` — so a
    /// consumer never has to decide whether absence means "no metrics" or "an
    /// engine that predates them".
    #[serde(default)]
    pub metrics: Vec<Metric>,
    /// Things that look wrong, with the measurement that made them look wrong
    /// (FR-064). **Advisory always** — a suspicion is a claim about a shape,
    /// not a verdict, and it affects no total and no exit code.
    ///
    /// Empty — and so absent — for a corpus whose suites all check every
    /// sample, which keeps FR-050-AC-7 byte-identity for every repository
    /// already clean.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suspicions: Vec<crate::skeptic::Suspicion>,
    /// Documents this result does not contain because they were not read
    /// (FR-024-AC-13). Omitted when every document was read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread_documents: Vec<crate::corpus::UnreadInput>,
    /// Source files that this result does not contain because they were not
    /// read (FR-051-AC-81): their tests back nothing. Omitted when every one
    /// was read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread_sources: Vec<crate::corpus::UnreadInput>,
    pub totals: CoverageTotals,
}

/// `skip_serializing_if` predicate for the FR-050-AC-24 count: zero is the
/// no-op case every pre-existing report was in, so it stays off the wire.
fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A declaration that produced no rows for a reason the operator can act on
/// (CR-054): no scope at all, an archetype no document has, or a declared
/// auxiliary document that could not be read.
///
/// Non-fatal and never an exit code on its own — but since CR-049 made body
/// selection load-bearing on the declaration, a silent one of these is an
/// engine that parsed nothing and reported full coverage of nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageDiagnostic {
    /// The declaration's name, as the model authored it.
    pub declaration: String,
    /// Stable machine token, shared with `quire validate`'s bundle warnings.
    pub reason: String,
    pub message: String,
    /// The unreadable document, when the diagnostic is about one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// One-based source line at the smallest repair locus, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// The vocabulary or catalog value the diagnostic is about, verbatim, when
    /// it is about exactly one (FR-054-AC-12, CR-091).
    /// `uncatalogued-verification-method` carries the authored method here —
    /// the same string the obligation records carry in `method` — so a
    /// consumer joins the two by equality instead of regexing a human
    /// sentence, which was the only recovery path before (#179; quoin#168's
    /// mismatch/uncatalogued split is the filed reader).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Stable structured repair guidance. Optional on input so retained
    /// pre-#364 payloads still deserialize; every current producer populates
    /// it before serialization.
    #[serde(default, flatten)]
    pub guidance: Option<crate::finding::FindingGuidance>,
}

/// Stable reason tokens emitted by coverage diagnostics.
///
/// This is the engine-side registry. Keep reason construction behind these
/// values so consumers can validate fixture vocabularies by equality.
pub const COVERAGE_DIAGNOSTIC_REASONS: &[&str] = &[
    "archetype-matches-nothing",
    "catch-all-universal",
    "duplicate-formalizes-claim",
    "formalizes-unbound",
    "formalizes-unknown-id",
    "function-not-evidence",
    "hollow-denominator",
    "id-column-matches-nothing",
    "id-outside-id-column",
    "implements-syntax-unattached",
    "legacy-implements-form",
    "low-symbol-binding",
    "marker-id-not-literal",
    "model-mints-nothing",
    "no-symbol-bound",
    "not-in-tag-channel",
    "obligation-row-states-nothing",
    "outside-entry-paths",
    "partial-implements-attribute-match",
    "partial-implements-syntax-match",
    "parent-children-all-match",
    "parent-target-has-no-children",
    "range-in-trace-tag",
    "repeated-frontmatter-key",
    "section-holds-no-table",
    "section-matches-nothing",
    "status-column-matches-nothing",
    "target-id-unreferenced",
    "trace-id-outside-marker",
    "untracked-id-near-miss",
    "untracked-id-has-minted-children",
    "uncatalogued-verification-method",
    "undeclared-coverage-vocabulary",
    "unresolved-qualified-trace-id",
];

/// How one declared vocabulary value stands in the bundle (FR-059-AC-9,
/// CR-091).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VocabularyValueState {
    /// A document of the projected archetype claims it: a requirement exists.
    /// Wins over `excused` when a value is both claimed and recorded absent —
    /// the stale absence record is then the consumer's finding to make.
    Owned,
    /// The declared justified-absence field records it — somebody wrote the
    /// value down as deliberately not addressed. Whether the excuse was earned
    /// is verdict policy and stays out of the engine (FR-059-CON-2).
    Excused,
    /// Nothing claims it and nothing excuses it — the residue the warning
    /// stream reports.
    Unowned,
}

/// One declared vocabulary value, classified (FR-059-AC-9, CR-091).
///
/// The `quire validate` warning stream reports only the unowned residue, so a
/// consumer could not tell an owned value from an excused one — very different
/// facts: one means a requirement exists, the other means the check went quiet
/// because somebody wrote the value into the justified-absence field. Before
/// this record the only recovery was to open every document in the bundle and
/// parse its frontmatter (`agent-ix/quire-rs#179`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VocabularyValueRecord {
    /// The `vocabulary_coverage` declaration's name.
    pub vocabulary: String,
    /// The projected archetype (the declaration's `from`).
    pub archetype: String,
    /// The frontmatter field whose schema `enum` is the vocabulary.
    pub field: String,
    /// The declared `<check>` severity token, joining the record to the
    /// warning stream's findings.
    pub check: String,
    /// The vocabulary value, verbatim from the schema enum.
    pub value: String,
    /// The classification.
    pub state: VocabularyValueState,
    /// Scope-relative documents that decide the state: the claimants for
    /// `owned`, the justified-absence recorders for `excused`, empty for
    /// `unowned`.
    pub documents: Vec<String>,
}

/// One document's derived obligations, as a `coverage_matrix` entry (CR-187,
/// FR-050-AC-48).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageMatrixRequirement {
    /// The obligation group's stating document, scope-relative.
    pub document: String,
    /// The document's frontmatter `criticality`, exactly as written (FR-082).
    /// Absent when the document states none; never defaulted, inferred or
    /// validated here — the module schema owns the enumeration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criticality: Option<serde_json::Value>,
    /// The values the document states for the module's declared
    /// `carried_fields`, each exactly as written, under its declared name
    /// (FR-090). Absent when the document states none; never defaulted,
    /// inferred or validated here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<serde_json::Map<String, serde_json::Value>>,
    /// Ordered exactly as `obligation::derive` already orders its output
    /// (declaration order, document path, row ordinal), restricted to this
    /// document.
    pub criteria: Vec<CoverageMatrixCriterion>,
}

/// A document's frontmatter `criticality`, verbatim whatever its type.
///
/// A missing or null key is `None`.
pub(crate) fn document_criticality(
    doc: &crate::corpus::walk::LoadedDocument,
) -> Option<serde_json::Value> {
    doc.frontmatter()?
        .get("criticality")
        .filter(|value| !value.is_null())
        .cloned()
}

/// The values one document states for the declared carried fields, as written;
/// `None` when it states none (FR-090). The per-document read behind
/// [`carried_values`], for any entry that needs it without an obligation.
pub(crate) fn carried_for(
    doc: &crate::corpus::walk::LoadedDocument,
    model: &TraceabilityModel,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let (kind, frontmatter) = (doc.concept_type()?, doc.frontmatter()?);
    let carried: serde_json::Map<_, _> = model
        .carried_fields
        .iter()
        .filter(|field| field.from.iter().any(|from| from == kind))
        .filter_map(|field| {
            let value = frontmatter.get(&field.key).filter(|v| !v.is_null())?;
            Some((field.name.clone(), value.clone()))
        })
        .collect();
    (!carried.is_empty()).then_some(carried)
}

/// Each document's declared carried values, as written (FR-090), keyed by the
/// scope-relative path the obligations carry. A document that states none has
/// no entry. The value is read from the document alone: never inferred from a
/// related document, another field, or `criticality`.
fn carried_values(
    spec: &Spec,
    root: &Path,
    model: &TraceabilityModel,
) -> BTreeMap<String, serde_json::Map<String, serde_json::Value>> {
    let mut out = BTreeMap::new();
    if model.carried_fields.is_empty() {
        return out;
    }
    for doc in spec.documents() {
        if let Some(carried) = carried_for(doc, model) {
            out.insert(declared_tables::relative_path(root, &doc.path), carried);
        }
    }
    out
}

/// One derived obligation, as a `coverage_matrix` criterion (CR-187,
/// FR-050-AC-48/49).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageMatrixCriterion {
    /// The obligation's own id.
    pub id: String,
    /// The obligation's own statement text, verbatim and untruncated,
    /// exactly as [`crate::obligation::Obligation::statement`] already holds
    /// it (CR-188) — so the `quire matrix` renderer can show a criterion's
    /// statement without re-deriving obligations or re-reading documents.
    pub statement: String,
    /// The obligation's declared verification method, when it states one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// One per distinct `(path, line, column)` `verifies` relation bound to
    /// this id — never collapsed on qualified name alone, since a TypeScript
    /// registration's qualified name is ignorant of its enclosing suite
    /// (FR-051-AC-21). Empty, never absent, for a criterion with no binder.
    pub binders: Vec<CoverageMatrixBinder>,
    /// Diagnostic-only source claims that name this criterion but provide no
    /// backing (FR-050-AC-68). Empty and omitted when every claim backs or no
    /// source claim names the criterion.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unbacked_claims: Vec<CoverageMatrixUnbackedClaim>,
    /// Separate retained record binders; present even when empty in evidence mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_binders: Option<Vec<crate::evidence::RecordBinder>>,
    /// Native selected identity rendering, including unmapped criteria.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<crate::evidence::TargetLocus>,
    /// The computed static status (FR-050-AC-49).
    pub status: CoverageMatrixStatus,
}

/// Why one source occurrence naming a matrix criterion did not provide
/// backing (FR-050-AC-68).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CoverageMatrixClaimReason {
    /// The id occurs in a comment or docstring outside a declared marker.
    UnmarkedTraceId,
}

impl CoverageMatrixClaimReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::UnmarkedTraceId => "unmarked-trace-id",
        }
    }
}

/// One non-backing source claim shown beside a matrix criterion
/// (FR-050-AC-68).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageMatrixUnbackedClaim {
    /// The reason the occurrence does not provide backing.
    pub reason: CoverageMatrixClaimReason,
    /// The criterion id exactly as the source occurrence states it.
    pub id: String,
    /// Repo-relative, `/`-separated source path.
    pub path: String,
    /// 1-based line of the claim.
    pub line: usize,
    /// Qualified source symbol, or file path for a module-header occurrence.
    pub symbol: String,
}

impl CoverageMatrixUnbackedClaim {
    fn sort_key(&self) -> (&str, usize, &str, &str, &str) {
        (
            &self.path,
            self.line,
            &self.symbol,
            self.reason.as_str(),
            &self.id,
        )
    }

    fn sort_and_dedup(claims: &mut Vec<Self>) {
        claims.sort_by(|left, right| left.sort_key().cmp(&right.sort_key()));
        claims.dedup_by(|left, right| left == right);
    }
}

/// One binding test symbol of a `coverage_matrix` criterion (CR-187,
/// FR-050-AC-48), deterministically ordered by
/// `(path, line, column, qualified_name, kind)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageMatrixBinder {
    /// Repo-relative, `/`-separated.
    pub path: String,
    /// 1-based declaration line (FR-051-AC-23).
    pub line: usize,
    /// 1-based UTF-8 byte declaration column (FR-051-AC-23).
    pub column: usize,
    pub qualified_name: String,
    /// `SymbolKind` label.
    pub kind: String,
    /// Whether FR-051-AC-27 marks this binder ignored. Serialized only when
    /// `true`, matching the symbol-table record and `VerifiesRelation`.
    #[serde(default, skip_serializing_if = "crate::symbol_table::is_false")]
    pub ignored: bool,
    /// FR-051-AC-113. Serialized only when `true`.
    #[serde(default, skip_serializing_if = "crate::symbol_table::is_false")]
    pub gated: bool,
}

/// A `coverage_matrix` criterion's computed static status (CR-187,
/// FR-050-AC-49) — never read from an authored column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CoverageMatrixStatus {
    /// Explicit retained backing for the exact selected criterion.
    QualifiedRecord,
    /// The criterion's own declaration is explicitly retired.
    Retired,
    /// One or more binders, at least one neither ignored nor gated.
    Tagged,
    /// Zero binders.
    Untagged,
    /// One or more binders, every one marked ignored (FR-051-AC-27).
    TaggedByIgnoredTest,
    /// No binder runs in every build, and at least one is gated by a `cfg`
    /// (FR-051-AC-113). Backed, as `Tagged` is.
    TaggedByGatedTest,
    /// A live criterion's declared `method` is in `no_source_symbol`;
    /// this takes precedence over its binder count.
    MethodWithoutSymbol,
    /// No binder, and a passing row of an `Inspections` document names the
    /// criterion (FR-050-AC-85). A kept record, not backing.
    InspectionRecord,
}

impl CoverageReport {
    /// Unbacked rows exempt from the strict verdict (FR-050-AC-65).
    pub fn strict_exempt_unbacked(&self) -> usize {
        self.unbacked_rows
            .iter()
            .filter(|row| row.strict_exempt)
            .count()
    }

    /// Unbacked rows that decide the strict verdict and the `error`-promoted
    /// `coverage:unbacked-row` check: every unbacked row except the
    /// strict-exempt ones (FR-050-AC-66).
    pub fn non_exempt_unbacked(&self) -> usize {
        self.unbacked_rows.len() - self.strict_exempt_unbacked()
    }

    /// Refuse a result that a document or a source file is missing from. A strict consumer
    /// calls this first: no number of an incomplete result can pass.
    pub fn require_all_read(&self) -> Result<(), crate::corpus::InputsUnread> {
        crate::corpus::unread::require_all_read(&self.unread_documents, &self.unread_sources)
    }

    /// The report as JSON — the `quire coverage` stdout payload.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("coverage report serializes")
    }
}

/// Drop from `graph` the `formalizes` relations whose id the corpus does not
/// resolve (FR-094-AC-5), so the relations that search and the symbol table
/// read name only requirements that exist. [`compute`] still reports each
/// dropped id as `formalizes-unknown-id`.
///
/// A registry that declares no traceability model resolves nothing, so the
/// graph is left as bound.
pub fn resolve_formalizes(graph: &mut SymbolGraph, spec: &Spec, registry: &Registry, root: &Path) {
    if let Some(model) = registry.traceability() {
        reconcile::resolve_formalizes(graph, spec, model, root, None);
    }
}

/// [`resolve_formalizes`] for a run that reconciles retained evidence: the
/// ids the corpus carries are the evidence inventory's, exactly as in
/// [`compute_with_evidence`], so relations and diagnostics agree.
pub fn resolve_formalizes_with_evidence(
    graph: &mut SymbolGraph,
    spec: &Spec,
    registry: &Registry,
    root: &Path,
    backing: &crate::evidence::BackingInput<'_>,
) {
    if let Some(model) = registry.traceability() {
        let mut evidence = crate::evidence::ReconciledEvidence::new(backing);
        evidence.check_context(spec, model, root);
        reconcile::resolve_formalizes(graph, spec, model, root, Some(&evidence));
    }
}

/// Reconcile declared targets, declared reference rows, and scanned source
/// trace tags into a coverage report.
///
/// `root` is the scope root every emitted path is relative to; the symbol
/// `graph` comes from [`crate::symbols::trace::bind`].
pub fn compute(
    spec: &Spec,
    registry: &Registry,
    graph: &SymbolGraph,
    root: &Path,
) -> Result<CoverageReport, CoverageError> {
    compute_with_declared_ids(spec, registry, graph, root).map(|(report, _)| report)
}

/// [`compute`], with every id the corpus states as its own: a trace target's, a
/// declared reference row's or an obligation's.
///
/// A test may carry any of these ids, and none of them is in the report's
/// `untracked_symbols`. A consumer that reads trace ids from somewhere other
/// than the source tells a declared id from one that names nothing by this set.
/// It is not a member of the report, whose serialized form it would only repeat
/// the corpus in.
#[implements("FR-050-AC-86")]
pub fn compute_with_declared_ids(
    spec: &Spec,
    registry: &Registry,
    graph: &SymbolGraph,
    root: &Path,
) -> Result<(CoverageReport, BTreeSet<String>), CoverageError> {
    compute_inner(spec, registry, graph, root, None, false)
}

/// Compute the retained coverage declarations needed to build a design matrix.
///
/// A design matrix can report dropped required relations alongside valid
/// declarations. All other dropped declaration kinds remain fatal, and the
/// ordinary [`compute`] entry point remains strict.
#[implements("FR-092-AC-20")]
pub fn compute_coverage_for_design_matrix(
    spec: &Spec,
    registry: &Registry,
    graph: &SymbolGraph,
    root: &Path,
) -> Result<CoverageReport, CoverageError> {
    compute_inner(spec, registry, graph, root, None, true).map(|(report, _)| report)
}

/// Reconcile explicit owner-neutral retained backing alongside source claims.
///
/// This low-level projection is not a qualification certificate. Consumers use
/// the Quoin bridge's private qualified view after its actual audit/qualification.
/// [`EvidenceCoverageMode::DesignMatrix`] permits only dropped required
/// relations, which the design matrix reports individually; the strict mode
/// refuses every dropped declaration.
#[implements("FR-092-AC-20")]
pub fn compute_with_evidence(
    spec: &Spec,
    registry: &Registry,
    graph: &SymbolGraph,
    root: &Path,
    backing: &crate::evidence::BackingInput<'_>,
    mode: EvidenceCoverageMode,
) -> Result<CoverageReport, CoverageError> {
    compute_inner(
        spec,
        registry,
        graph,
        root,
        Some(backing),
        mode == EvidenceCoverageMode::DesignMatrix,
    )
    .map(|(report, _)| report)
}

#[implements("FR-092-AC-20", "FR-050-AC-80")]
fn compute_inner(
    spec: &Spec,
    registry: &Registry,
    graph: &SymbolGraph,
    root: &Path,
    backing: Option<&crate::evidence::BackingInput<'_>>,
    allow_dropped_required_relations: bool,
) -> Result<(CoverageReport, BTreeSet<String>), CoverageError> {
    if !graph.unavailable_languages.is_empty() {
        return Err(crate::symbols::ExtractionUnavailable {
            languages: graph.unavailable_languages.clone(),
        }
        .into());
    }
    if !allow_dropped_required_relations
        || registry.dropped_declarations().any(|(_, declaration)| {
            declaration.kind != crate::traceability::DeclarationKind::RequiredRelation
        })
    {
        registry.require_complete_model()?;
    }
    let model = registry
        .traceability()
        .ok_or(CoverageError::ModelUndeclared)?;
    let mut evidence = backing.map(crate::evidence::ReconciledEvidence::new);
    if let Some(evidence) = &mut evidence {
        evidence.check_context(spec, model, root);
    }
    let spec = &*spec.with_reference_fields(registry);
    let (mut report, minting_census, declared_ids) =
        reconcile(spec, model, graph, root, registry, evidence.as_ref());
    // CR-028: the criteria counts are computed here rather than inside
    // `reconcile`, which reconciles against the declared model alone and takes
    // no `Registry`. The vocabularies the classifier reads hang off the same
    // `registry` this function already holds.
    report.criteria = criteria_counts(spec, registry, model, root);
    // Set as a pair, so a consumer never sees a criteria count without the
    // property-shaped count it is the denominator of.
    if !report.criteria.is_empty() {
        report.totals.criteria = Some(report.criteria.iter().map(|c| c.criteria).sum());
        report.totals.property_shaped =
            Some(report.criteria.iter().map(|c| c.property_shaped).sum());
        report.totals.specific_shaped =
            Some(report.criteria.iter().map(|c| c.specific_shaped).sum());
    }
    // FR-059-AC-9 (CR-091): also here rather than in `reconcile`, because the
    // vocabulary lives in an archetype's frontmatter schema, which only the
    // `Registry` can read.
    let (vocabulary_records, dead_declarations) =
        crate::corpus::vocabulary_coverage::coverage_records(spec, registry, root);
    report.vocabulary_coverage = vocabulary_records;
    report.diagnostics.extend(dead_declarations);
    // FR-090: the vocabulary of each carried field lives in the same schemas.
    report.carried_vocabulary = crate::corpus::field_rules::carried_vocabulary(registry).values;
    // FR-050-AC-80: a document that was not read is in none of the counts.
    report.unread_documents = spec.unread_documents(Some(registry), &[root]);
    let criteria_not_read = criteria_not_read(model, &report);
    report.unread_documents.extend(criteria_not_read);
    report
        .unread_documents
        .sort_by(|left, right| left.path.cmp(&right.path));
    // FR-063: last, because a metric describes a number the steps above
    // finished computing — `criteria` in particular is set here rather than in
    // `reconcile`.
    report.metrics = coverage_metrics(&report, model, graph, minting_census);
    report
        .diagnostics
        .extend(hollow_denominators(&report.metrics));
    // #261: after `criteria` is populated, and beside the hollow-denominator
    // check for the same reason — both are about a number the report already
    // publishes, said in a form a reader can open.
    report
        .diagnostics
        .extend(catch_all_documents(&report.criteria));
    report
        .diagnostics
        .extend(repeated_key_diagnostics(spec, model, root));
    for diagnostic in &mut report.diagnostics {
        diagnostic.guidance = Some(diagnostics::guidance_for(diagnostic));
    }
    for suspicion in &mut report.suspicions {
        suspicion.guidance = Some(suspicion.structured_guidance());
    }
    Ok((report, declared_ids))
}

/// The documents a counted trace target selected and read no rows from
/// (FR-050-AC-88), one entry each.
#[implements("FR-050-AC-88")]
fn criteria_not_read(
    model: &TraceabilityModel,
    report: &CoverageReport,
) -> Vec<crate::corpus::UnreadInput> {
    let counted: BTreeSet<&str> = model
        .trace_targets
        .iter()
        .filter(|target| target.evidence != TraceTargetEvidence::ReferenceOnly)
        .map(|target| target.name.as_str())
        .collect();
    let mut seen = BTreeSet::new();
    report
        .diagnostics
        .iter()
        .filter(|found| {
            matches!(
                found.reason.as_str(),
                "section-matches-nothing" | "id-column-matches-nothing" | "section-holds-no-table"
            ) && counted.contains(found.declaration.as_str())
        })
        .filter_map(|found| Some((found.path.as_ref()?, &found.message)))
        .filter(|(path, _)| seen.insert(path.as_str()))
        .map(|(path, message)| crate::corpus::UnreadInput {
            path: path.clone(),
            repo: None,
            reason: crate::corpus::UnreadReason::CriteriaNotRead,
            message: message.clone(),
        })
        .collect()
}

/// Every headline number the coverage payload emits, enveloped (FR-063-AC-3).
///
/// The set is fixed rather than derived: a metric exists because somebody
/// renders it as a ratio, and a list that grew automatically with the struct
/// would fill up with fields nobody divides.
fn coverage_metrics(
    report: &CoverageReport,
    model: &TraceabilityModel,
    graph: &SymbolGraph,
    minting: declared_tables::MintingCensus,
) -> Vec<Metric> {
    // The premise under `backed/total`: source symbols that bound a trace id.
    // Summed across languages, because the ratio is bundle-wide and a per
    // language split already exists in `binding_census`.
    let bound_symbols: usize = report.binding_census.iter().map(|c| c.bound).sum();
    let tagged_symbols: usize = report.binding_census.iter().map(|c| c.tagged).sum();
    let walked_symbols: usize = report.binding_census.iter().map(|c| c.candidates).sum();

    let mut metrics = vec![Metric::measured(
        "coverage.backed",
        "matrix row",
        "rows of the declared reference tables whose trace target is bound by at \
         least one source symbol; `matched` counts the evidence symbols that bound \
         a trace id out of the `examined` evidence symbols walked, so matched 0 of \
         a non-zero examined is a ratio computed over a corpus the binder could not \
         read",
        report.totals.backed,
        report.totals.total,
        walked_symbols,
        bound_symbols,
    )];

    metrics.push(Metric::measured(
        "authoring.tag_rate",
        "evidence symbol",
        "evidence symbols whose attached annotation block carries an id-shaped token, \
         whether or not the declared trace grammar can read it; `value` counts tagged \
         symbols, while `matched` counts candidates classified as tagged or untagged so \
         an honest zero is not mistaken for an unread population",
        tagged_symbols,
        walked_symbols,
        walked_symbols,
        walked_symbols,
    ));

    metrics.push(
        match (report.totals.property_shaped, report.totals.criteria) {
            (Some(shaped), Some(criteria)) => Metric::measured(
                "coverage.property_shaped",
                "acceptance criterion",
                "criteria the FR-052 classifier reads a property shape from; `matched` \
             counts criteria that reached the classifier at all",
                shaped,
                criteria,
                criteria,
                criteria,
            ),
            _ => Metric::not_computed(
                "coverage.property_shaped",
                "acceptance criterion",
                "criteria the FR-052 classifier reads a property shape from",
                MetricShape::Ratio,
                "no corpus document in scope binds an acceptance criterion, so nothing \
             was classified",
            ),
        },
    );

    // CR-095: the honest companion to `coverage.property_shaped`. Emitted as
    // its own metric rather than as a field on that one, because a reader who
    // sees only the first number must be able to find the second by name — the
    // whole failure being that 54% travels and 8% does not.
    metrics.push(
        match (report.totals.specific_shaped, report.totals.criteria) {
            (Some(specific), Some(criteria)) => Metric::measured(
                "coverage.specific_shaped",
                "acceptance criterion",
                "extractable criteria whose shape names what property to write — every \
             shape but the `universal` catch-all, `example` and `unclassified`; \
             `matched` counts criteria that reached the classifier. NOT a quality \
             ranking: a `universal` criterion is often the right thing to write",
                specific,
                criteria,
                criteria,
                criteria,
            ),
            _ => Metric::not_computed(
                "coverage.specific_shaped",
                "acceptance criterion",
                "extractable criteria whose shape names what property to write",
                MetricShape::Ratio,
                "no corpus document in scope binds an acceptance criterion, so nothing \
             was classified",
            ),
        },
    );

    // #226, folded: an absent list and an uncomputed one are the same bytes.
    // Here they are different states.
    metrics.push(if model.vocabularies.no_source_symbol.is_empty() {
        Metric::not_computed(
            "coverage.no_symbol_rows",
            "matrix row",
            "unbacked rows exempted by a verification method that mints no source \
             symbol",
            MetricShape::Count,
            "the module declares no `vocabularies.no_source_symbol`, so no row can \
             be exempt by its method and every unbacked row reads as a missing test",
        )
    } else {
        Metric::counted(
            "coverage.no_symbol_rows",
            "matrix row",
            "unbacked rows whose declared test type is in the module's \
             `no_source_symbol` vocabulary, counted over every row reconciled",
            report.no_symbol_rows.len(),
            report.totals.total,
            report.totals.total,
        )
    });

    metrics.push(if model.trace_tags.implements.is_empty() {
        Metric::not_computed(
            "coverage.implements",
            "production symbol",
            "production symbols carrying a declared `implements` marker",
            MetricShape::Count,
            "the module declares no `trace_tags.implements` forms, so the \
             requirement-to-code relation was never derived — this is unasked, not \
             none",
        )
    } else {
        Metric::counted(
            "coverage.implements",
            "production symbol",
            "production symbols carrying at least one declared `implements` marker, \
             counted over the production symbols examined; a zero means none is \
             annotated, not that none was read",
            graph.implements_bound,
            graph.implements_candidates,
            graph.implements_candidates,
        )
    });

    // FR-063-AC-7 (CR-117, #270): the premise under every minting number.
    //
    // `coverage.backed` answers "how many declared rows are backed by a test".
    // It cannot answer "were the rows found at all", and that is the question
    // 88 of 239 repositories fail: the archetype matches, the declared section
    // does not, and those TC ids never reach the denominator. A CANDIDATE
    // census counted 3,514 across 88 repositories, and that is not the causal
    // size of the section defect: CR-118 measured the fix at +83 rows, the
    // population being confounded with id-column mismatch (#318). A repository in
    // that state reports a *smaller* `total` and a plausible percentage, so
    // nothing in the payload distinguished it from a repository with fewer
    // tests.
    //
    // A RATIO, and the shape matters (CR-102). `matched` and `examined` are
    // the same pair of counts as `value` and `population` here, because the
    // measurement's input IS its population — one document offered to one
    // minting declaration. That makes `is_hollow` fire exactly when no
    // declaration found any of its sections, which is a ratio published over a
    // corpus none of whose minting tables were read. It stays quiet on the
    // honest zeroes: a bundle with no documents of any minting archetype
    // examines nothing, and one whose sections are all found matches
    // everything.
    metrics.push(if model.trace_targets.is_empty() {
        Metric::not_computed(
            "minting.section_hit_rate",
            "declared minting document",
            "documents whose declared minting section was found, over the documents \
             the declaration's archetype selected",
            MetricShape::Ratio,
            "the model declares no `trace_targets`, so no document was selected for \
             minting and there is no section to look for",
        )
    } else {
        Metric::measured(
            "minting.section_hit_rate",
            "declared minting document",
            "documents whose declared `section:` heading was found, over the documents \
             a required trace target's `archetype:` selected and its `exclude:` kept, \
             plus documents where an optional target's section was present; counted per \
             (trace target, document) pair. An optional absent section is outside the \
             population. A required miss reads the archetype right and the heading wrong, \
             so the whole table is stranded and its ids never enter `coverage.backed`'s \
             denominator at all",
            minting.section_found,
            minting.selected,
            minting.selected,
            minting.section_found,
        )
    });

    metrics
}
/// Return a stable scope-relative path using the declaration scanner's path
/// normalization (CR-038).
pub(crate) fn relative(root: &Path, path: &Path) -> String {
    declared_tables::relative_path(root, path)
}

#[cfg(test)]
mod coverage_matrix_unbacked_claim_tests {
    use ix_trace_rs::trace;

    use super::{CoverageMatrixClaimReason, CoverageMatrixUnbackedClaim};

    fn claim(
        reason: CoverageMatrixClaimReason,
        path: &str,
        line: usize,
        symbol: &str,
    ) -> CoverageMatrixUnbackedClaim {
        CoverageMatrixUnbackedClaim {
            reason,
            id: "FR-001-AC-2".to_string(),
            path: path.to_string(),
            line,
            symbol: symbol.to_string(),
        }
    }

    #[trace("FR-050-AC-68")]
    #[test]
    fn unbacked_claims_sort_and_deduplicate_exact_records() {
        let duplicate = claim(
            CoverageMatrixClaimReason::UnmarkedTraceId,
            "src/a.rs",
            4,
            "tests::alpha",
        );
        let later = claim(
            CoverageMatrixClaimReason::UnmarkedTraceId,
            "src/z.rs",
            9,
            "tests::omega",
        );
        let earlier = claim(
            CoverageMatrixClaimReason::UnmarkedTraceId,
            "src/a.rs",
            2,
            "tests::zeta",
        );
        let same_line_later_symbol = claim(
            CoverageMatrixClaimReason::UnmarkedTraceId,
            "src/a.rs",
            4,
            "tests::omega",
        );
        let mut claims = vec![
            later.clone(),
            same_line_later_symbol.clone(),
            duplicate.clone(),
            earlier.clone(),
            duplicate.clone(),
        ];

        CoverageMatrixUnbackedClaim::sort_and_dedup(&mut claims);

        assert_eq!(
            claims,
            vec![earlier, duplicate, same_line_later_symbol, later],
            "claims sort by path, line, symbol, reason, then id and exact duplicates collapse"
        );
        let sorted = claims.clone();
        CoverageMatrixUnbackedClaim::sort_and_dedup(&mut claims);
        assert_eq!(
            claims, sorted,
            "normalization is deterministic and idempotent"
        );
    }
}
