//! Two-way relation coverage report.
//!
//! [`required_relations`](super::required_relations) reports a document that
//! lacks a declared edge as an advisory finding. This module reads the same
//! declarations and produces a **report**: one row per obliged document, with
//! what is linked to it and how well that is verified.
//!
//! Nothing here is engine knowledge: no archetype, verb, field or value is
//! written in this file. The rows exist because a module declared a
//! `required_relations` entry, the `state` is the declared-relation satisfaction, and the
//! verification is read from the `coverage_matrix` the caller supplies.
//! The report adds no declaration and no graph walk of its own, and writes
//! nothing back to any document.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde::Serialize;

use super::declared_tables::{relative_path, ExcludeSet};
use super::relation_edges::{RelationContext, RelationEdges};
use super::required_relations::{
    excluded_by_to_require, holds_selected, is_satisfied, names_kind_mismatch, obliged,
    passes_to_require, rejected_by_to_where,
};
use super::spec::Spec;
use super::unread::{require_all_read, InputsUnread, UnreadInput};
use crate::coverage::{CoverageMatrixRequirement, CoverageMatrixStatus};
use crate::registry::Registry;
use crate::traceability::{RelationDirection, RequiredRelation};

/// What the report reads from one corpus member: the root its paths are
/// relative to, and its `coverage_matrix` ([`crate::CoverageReport`]).
#[derive(Debug, Clone, Copy)]
pub struct RelationReportMember<'a> {
    /// The member's repository root. Relation `exclude` globs and the matrix's
    /// `document` paths are relative to it, and the report's `path` fields are
    /// relative to it.
    pub root: &'a Path,
    /// The member's `coverage_matrix`; empty when its module declares no
    /// `obligations:` source.
    pub matrix: &'a [CoverageMatrixRequirement],
    /// The `unread_sources` of the same report. The matrix cannot show that a
    /// test is missing because its file was not read.
    pub unread_sources: &'a [UnreadInput],
}

/// Why a relation report could not be produced.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RelationReportError {
    /// A named relation is declared by no loaded module.
    #[error("no loaded module declares required relation '{name}'")]
    UnknownRelation {
        /// The name as supplied.
        name: String,
    },
    /// A `design_relations` entry names a relation no loaded module declares.
    #[error(
        "design_relations entry '{name}' names no required relation declared by a loaded module"
    )]
    UnknownDesignRelation {
        /// The entry as declared.
        name: String,
    },
    /// Declarations of the selected modules were dropped at load, so the report
    /// would be computed over a model they did not declare.
    #[error(transparent)]
    DeclarationsDropped(#[from] crate::traceability::DroppedDeclarations),
    /// One [`RelationReportMember`] is supplied per corpus member.
    #[error("corpus has {members} member(s) but {supplied} member input(s) were supplied")]
    MemberCount {
        /// Members in the corpus.
        members: usize,
        /// Inputs supplied.
        supplied: usize,
    },
}

/// A verification status, derived from the `coverage_matrix`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verification {
    /// At least one measured criterion, and every one is backed.
    Verified,
    /// At least one backed and at least one measured criterion not backed.
    Partial,
    /// At least one measured criterion, none backed.
    Unverified,
    /// No matrix entry, or no non-retired measured criterion.
    NotTracked,
}

/// Whether the relation is satisfied for a row's document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RowState {
    /// The relation is not satisfied.
    Uncovered,
    /// The relation is satisfied.
    Covered,
}

/// A document's criteria counts; `not_measured` is visible so its exclusion
/// from the denominator is too.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Criteria {
    /// Criteria with status `tagged`, `gated` or `qualified-record`.
    pub backed: usize,
    /// Measured criteria not backed.
    pub unbacked: usize,
    /// Criteria whose method mints no source symbol.
    pub not_measured: usize,
}

impl Criteria {
    fn verification(self) -> Verification {
        let measured = self.backed + self.unbacked;
        if measured == 0 {
            Verification::NotTracked
        } else if self.unbacked == 0 {
            Verification::Verified
        } else if self.backed == 0 {
            Verification::Unverified
        } else {
            Verification::Partial
        }
    }
}

/// A document in a row: the obliged one, or a resolved `linked` counterpart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowDocument {
    /// Artifact id.
    pub id: String,
    /// Path relative to the member's root.
    pub path: String,
    /// The document's archetype; absent for an untyped document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    /// The member's declared identity, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The document's own verification.
    pub verification: Verification,
    /// The counts the verification is computed from.
    pub criteria: Criteria,
    /// The keys the relation's `record_keys` selects from the document's
    /// composed record, ordered by key name; absent when the relation selects
    /// none or the document states none (FR-084).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<serde_json::Map<String, serde_json::Value>>,
}

/// The `where` value that selected a row's document, as authored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowSelector {
    /// The selector field.
    pub field: String,
    /// The document's value for it.
    pub value: serde_json::Value,
}

/// Whether a `linked` entry's counterpart is a loaded document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkResolution {
    /// The counterpart resolved to a loaded document.
    Resolved,
    /// The counterpart is absent from the corpus.
    Dangling,
}

/// A document on the other end of an accepted edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkedEntry {
    /// The target or source resolved to a loaded document.
    Resolved {
        /// The counterpart document.
        document: RowDocument,
        /// The accepted verb of the edge.
        verb: String,
        /// The distinct criterion ids of the pair's edges, in lexical order;
        /// empty when the pair is linked as a whole. `None` outside the
        /// design-element join (FR-086), which is the only report that carries
        /// the key.
        realized_criteria: Option<Vec<String>>,
    },
    /// An accepted-verb edge whose target is absent, satisfying a relation
    /// with `to: []`. It is never tracked: serialized `not-tracked` with zero
    /// criteria.
    Dangling {
        /// The target as authored.
        reference: String,
        /// The accepted verb of the edge.
        verb: String,
    },
}

impl LinkedEntry {
    /// Whether the counterpart resolved.
    pub fn resolution(&self) -> LinkResolution {
        match self {
            Self::Resolved { .. } => LinkResolution::Resolved,
            Self::Dangling { .. } => LinkResolution::Dangling,
        }
    }
}

impl Serialize for LinkedEntry {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Resolved<'a> {
            #[serde(flatten)]
            document: &'a RowDocument,
            verb: &'a str,
            resolution: LinkResolution,
            #[serde(skip_serializing_if = "Option::is_none")]
            realized_criteria: &'a Option<Vec<String>>,
        }
        #[derive(Serialize)]
        struct Dangling<'a> {
            reference: &'a str,
            verb: &'a str,
            resolution: LinkResolution,
            verification: Verification,
            criteria: Criteria,
        }
        match self {
            Self::Resolved {
                document,
                verb,
                realized_criteria,
            } => Resolved {
                document,
                verb,
                resolution: LinkResolution::Resolved,
                realized_criteria,
            }
            .serialize(serializer),
            Self::Dangling { reference, verb } => Dangling {
                reference,
                verb,
                resolution: LinkResolution::Dangling,
                verification: Verification::NotTracked,
                criteria: Criteria::default(),
            }
            .serialize(serializer),
        }
    }
}

/// An accepted-verb edge whose target is absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DanglingEntry {
    /// The target as authored.
    pub reference: String,
    /// The edge's verb.
    pub verb: String,
}

/// An accepted-verb edge whose target resolved outside the relation's `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KindMismatchEntry {
    /// The target's id.
    pub id: String,
    /// The target's member identity, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The target's archetype; absent for an untyped document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    /// The edge's verb.
    pub verb: String,
    /// The relation's `to` as declared.
    pub accepted: Vec<String>,
}

/// A counterpart of an accepted kind that `to_where` rejects or a `to_require`
/// test excludes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToRejectedEntry {
    /// The counterpart's id.
    pub id: String,
    /// The counterpart's member identity, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The `to_where` field, or the failed `to_require` test's field.
    pub field: String,
    /// The counterpart's value for it as authored; absent when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    /// Why a `to_require` test excluded the counterpart (FR-105); absent for a
    /// `to_where` rejection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// One obliged document of one relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RelationRow {
    /// The declaration's `name`.
    pub relation: String,
    /// The declaration's `check` token.
    pub check: String,
    /// The declaration's `direction`.
    pub direction: RelationDirection,
    /// The obliged document.
    pub document: RowDocument,
    /// Present only when the declaration has `where`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selector: Option<RowSelector>,
    /// Satisfaction of the declared relation.
    pub state: RowState,
    /// The aggregate over the row's tracked documents.
    pub verification: Verification,
    /// Documents on the other end of an accepted edge.
    pub linked: Vec<LinkedEntry>,
    /// Accepted-verb edges whose target is absent.
    pub dangling: Vec<DanglingEntry>,
    /// Accepted-verb edges whose target is outside `to`.
    pub kind_mismatch: Vec<KindMismatchEntry>,
    /// Counterparts of an accepted kind that the declaration's `to_where`
    /// rejects; omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub to_rejected: Vec<ToRejectedEntry>,
}

/// Row counts by state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct StateCounts {
    /// Rows not satisfied.
    pub uncovered: usize,
    /// Rows satisfied.
    pub covered: usize,
}

/// Row counts by verification.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct VerificationCounts {
    /// Rows `verified`.
    pub verified: usize,
    /// Rows `partial`.
    pub partial: usize,
    /// Rows `unverified`.
    pub unverified: usize,
    /// Rows `not-tracked`.
    #[serde(rename = "not-tracked")]
    pub not_tracked: usize,
}

/// A relation's row counts; every count is present even at zero.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct RelationSummary {
    /// Rows in the relation.
    pub rows: usize,
    /// Rows by state.
    pub state: StateCounts,
    /// Rows by verification.
    pub verification: VerificationCounts,
}

/// One declared relation and its rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RelationSection {
    /// The declaration's `name`.
    pub name: String,
    /// The declaration's `check` token.
    pub check: String,
    /// The declaration's `direction`.
    pub direction: RelationDirection,
    /// Row counts.
    pub summary: RelationSummary,
    /// Rows ordered by repo, document path and id.
    pub rows: Vec<RelationRow>,
}

/// The two-way relation coverage report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RelationReport {
    /// One section per reported relation, in declaration order.
    pub relations: Vec<RelationSection>,
    /// Load-time errors for required relations that could not be executed.
    /// Their valid siblings still appear in `relations`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<DroppedRelation>,
    /// Documents this result does not contain because they were not read
    /// (FR-024-AC-13). Omitted when every document was read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread_documents: Vec<UnreadInput>,
    /// Source files that this result does not contain because they were not
    /// read (FR-051-AC-81): their tests back nothing. Omitted when every one
    /// was read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread_sources: Vec<UnreadInput>,
    /// Generic flow report, present only when a loaded module declares rules.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow: Option<super::FlowReport>,
    /// The frontmatter keys given more than once in one mapping. Only the last
    /// value of each is in the report, so a relation stated in an earlier one
    /// is in no row.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub repeated_keys: Vec<RepeatedKeyEntry>,
}

/// A repeated frontmatter key of one corpus member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepeatedKeyEntry {
    /// The member's identity; absent when it declares none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The document, relative to the member's root.
    pub document: String,
    /// The key and the lines that give it.
    #[serde(flatten)]
    pub key: crate::parser::RepeatedKey,
}

/// Every repeated frontmatter key of the corpus, in member and document order.
#[implements("FR-084-AC-35")]
fn repeated_keys(corpus: &Spec, roots: &[&Path]) -> Vec<RepeatedKeyEntry> {
    roots
        .iter()
        .enumerate()
        .flat_map(|(member, root)| {
            let repo = corpus.member_identity(member).map(str::to_string);
            let view = corpus.member_view(member);
            view.documents()
                .iter()
                .flat_map(|document| {
                    document.repeated_keys().iter().map(|key| RepeatedKeyEntry {
                        repo: repo.clone(),
                        document: relative_path(root, &document.path),
                        key: key.clone(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

impl RelationReport {
    /// Refuse a result that a document or a source file is missing from. A strict consumer
    /// calls this first: no number of an incomplete result can pass.
    pub fn require_all_read(&self) -> Result<(), InputsUnread> {
        require_all_read(&self.unread_documents, &self.unread_sources)
    }
}

/// A required relation dropped while loading its declaring module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DroppedRelation {
    /// The module that declared the relation.
    pub module: String,
    /// The relation declaration's name.
    pub item: String,
    /// Why the relation could not be executed.
    pub reason: String,
}

/// Implements: FR-084
/// Produce the relation coverage report for `corpus`.
///
/// `members` holds one input per corpus member, in member order. `names`
/// restricts the report to the named relations; empty reports every declared
/// relation. Sections are in declaration order whatever order `names` is in.
pub fn relation_report(
    corpus: &Spec,
    registry: &Registry,
    members: &[RelationReportMember<'_>],
    names: &[String],
) -> Result<RelationReport, RelationReportError> {
    check_members(corpus, members)?;
    let corpus = &*corpus.with_reference_fields(registry);
    ensure_non_relation_declarations_complete(registry)?;
    let errors = dropped_relations(registry);
    let model = registry.traceability();
    let declared = model.map_or(&[][..], |m| m.required_relations.as_slice());
    if let Some(name) = names.iter().find(|n| {
        !declared.iter().any(|r| &r.name == *n) && !errors.iter().any(|error| &error.item == *n)
    }) {
        return Err(RelationReportError::UnknownRelation { name: name.clone() });
    }
    let relations: Vec<&RequiredRelation> = declared
        .iter()
        .filter(|r| names.is_empty() || names.contains(&r.name))
        .collect();
    Ok(report_of(
        corpus,
        registry,
        members,
        &relations,
        Linking::Plain,
        errors,
    ))
}

/// Implements: FR-086
/// Produce the design-element join for `corpus`: the [`relation_report`] over
/// the relations the loaded modules name in `design_relations`, in that order.
///
/// A requirement with no design element is a row with state `uncovered`, never
/// an absence, and each resolved `linked` entry carries `realized_criteria`.
/// A corpus whose modules name no design relation yields no sections. An entry
/// that names no declared relation is an error naming it, and no report.
pub fn design_join(
    corpus: &Spec,
    registry: &Registry,
    members: &[RelationReportMember<'_>],
) -> Result<RelationReport, RelationReportError> {
    check_members(corpus, members)?;
    let corpus = &*corpus.with_reference_fields(registry);
    ensure_non_relation_declarations_complete(registry)?;
    let errors = dropped_relations(registry);
    let Some(model) = registry.traceability() else {
        return Ok(RelationReport {
            relations: vec![],
            errors,
            unread_documents: unread_of(corpus, registry, members),
            unread_sources: unread_sources_of(corpus, members),
            flow: None,
            repeated_keys: repeated_keys(
                corpus,
                &members.iter().map(|m| m.root).collect::<Vec<_>>(),
            ),
        });
    };
    let relations = model
        .design_relations
        .iter()
        .map(|name| {
            model
                .required_relations
                .iter()
                .find(|r| &r.name == name)
                .ok_or_else(|| RelationReportError::UnknownDesignRelation { name: name.clone() })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(report_of(
        corpus,
        registry,
        members,
        &relations,
        Linking::Join,
        errors,
    ))
}

#[implements("FR-084-AC-33")]
fn unread_of(
    corpus: &Spec,
    registry: &Registry,
    members: &[RelationReportMember<'_>],
) -> Vec<UnreadInput> {
    let roots: Vec<&Path> = members.iter().map(|member| member.root).collect();
    corpus.unread_documents(Some(registry), &roots)
}

/// The unread source files of every member, each with the member's identity.
#[implements("FR-084-AC-34")]
fn unread_sources_of(corpus: &Spec, members: &[RelationReportMember<'_>]) -> Vec<UnreadInput> {
    let mut out = Vec::new();
    for (index, member) in members.iter().enumerate() {
        let repo = corpus.member_identity(index);
        out.extend(member.unread_sources.iter().map(|unread| UnreadInput {
            repo: repo.map(str::to_string),
            ..unread.clone()
        }));
    }
    out
}

fn check_members(
    corpus: &Spec,
    members: &[RelationReportMember<'_>],
) -> Result<(), RelationReportError> {
    if members.len() == corpus.member_count() {
        return Ok(());
    }
    Err(RelationReportError::MemberCount {
        members: corpus.member_count(),
        supplied: members.len(),
    })
}

fn report_of(
    corpus: &Spec,
    registry: &Registry,
    members: &[RelationReportMember<'_>],
    relations: &[&RequiredRelation],
    linking: Linking,
    errors: Vec<DroppedRelation>,
) -> RelationReport {
    let model_exclude = ExcludeSet::compile_validated(
        registry
            .traceability()
            .map_or(&[][..], |model| model.exclude.as_slice()),
    );
    let standing: Vec<BTreeMap<String, Criteria>> =
        members.iter().map(|m| standing_of(m)).collect();
    let roots: Vec<&Path> = members.iter().map(|m| m.root).collect();
    let context = RelationContext::build(corpus, registry, &roots);
    let mut records = RecordCache::new();
    let ctx = Context {
        corpus,
        registry,
        context: &context,
        members,
        standing: &standing,
        linking,
    };
    RelationReport {
        relations: relations
            .iter()
            .map(|relation| ctx.section(relation, &model_exclude, &mut records))
            .collect(),
        errors,
        unread_documents: unread_of(corpus, registry, members),
        unread_sources: unread_sources_of(corpus, members),
        flow: super::flow_rules::flow_report(
            corpus,
            registry,
            &context.flow_edges,
            &roots,
            context.evaluation_date,
        ),
        repeated_keys: repeated_keys(corpus, &roots),
    }
}

fn dropped_relations(registry: &Registry) -> Vec<DroppedRelation> {
    registry
        .dropped_declarations()
        .filter(|(_, declaration)| {
            declaration.kind == crate::traceability::DeclarationKind::RequiredRelation
        })
        .map(|(failure, declaration)| DroppedRelation {
            module: failure.module.clone(),
            item: declaration.item.clone(),
            reason: failure.reason.clone(),
        })
        .collect()
}

fn ensure_non_relation_declarations_complete(
    registry: &Registry,
) -> Result<(), RelationReportError> {
    if registry.dropped_declarations().any(|(_, declaration)| {
        declaration.kind != crate::traceability::DeclarationKind::RequiredRelation
    }) {
        registry.require_complete_model()?;
    }
    Ok(())
}

/// Criteria counts per document path, from one member's matrix.
fn standing_of(member: &RelationReportMember<'_>) -> BTreeMap<String, Criteria> {
    let mut out: BTreeMap<String, Criteria> = BTreeMap::new();
    for requirement in member.matrix {
        let counts = out.entry(requirement.document.clone()).or_default();
        for criterion in &requirement.criteria {
            match criterion.status {
                CoverageMatrixStatus::Retired => {}
                CoverageMatrixStatus::MethodWithoutSymbol => counts.not_measured += 1,
                CoverageMatrixStatus::Tagged
                | CoverageMatrixStatus::Gated
                | CoverageMatrixStatus::QualifiedRecord => {
                    counts.backed += 1;
                }
                CoverageMatrixStatus::Untagged
                | CoverageMatrixStatus::TaggedByIgnoredTest
                | CoverageMatrixStatus::InspectionRecord => {
                    counts.unbacked += 1;
                }
            }
        }
    }
    out
}

/// What a resolved `linked` entry carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Linking {
    /// The FR-084 shape.
    Plain,
    /// The FR-086 shape: plus `realized_criteria`.
    Join,
}

struct Context<'a> {
    corpus: &'a Spec,
    registry: &'a Registry,
    context: &'a RelationContext,
    /// Whether `linked` entries carry `realized_criteria`.
    linking: Linking,
    members: &'a [RelationReportMember<'a>],
    standing: &'a [BTreeMap<String, Criteria>],
}

/// Each document's extracted record, read once per report and shared by every
/// relation that selects keys from it. Owned by the report call, so no state is
/// shared across threads.
type RecordCache = BTreeMap<usize, Option<crate::validate_document::DocumentRecord>>;

/// Sort key of a counterpart: repo (absent first), then id, then verb.
type LinkKey = (Option<String>, String, String);

impl Context<'_> {
    fn section(
        &self,
        relation: &RequiredRelation,
        model_exclude: &ExcludeSet,
        records: &mut RecordCache,
    ) -> RelationSection {
        let mut rows: Vec<RelationRow> = Vec::new();
        let Some(edges) = self.context.edges_for(relation) else {
            return RelationSection {
                name: relation.name.clone(),
                check: relation.check.clone(),
                direction: relation.direction,
                summary: RelationSummary::default(),
                rows: Vec::new(),
            };
        };
        for (member, input) in self.members.iter().enumerate() {
            let view = self.corpus.member_view(member);
            for obliged in obliged(&view, edges, relation, input.root, model_exclude) {
                rows.push(self.row(relation, edges, obliged.slot, obliged.value, records));
            }
        }
        rows.sort_by(|a, b| {
            (&a.document.repo, &a.document.path, &a.document.id).cmp(&(
                &b.document.repo,
                &b.document.path,
                &b.document.id,
            ))
        });

        let mut summary = RelationSummary {
            rows: rows.len(),
            ..RelationSummary::default()
        };
        for row in &rows {
            match row.state {
                RowState::Uncovered => summary.state.uncovered += 1,
                RowState::Covered => summary.state.covered += 1,
            }
            let counts = &mut summary.verification;
            match row.verification {
                Verification::Verified => counts.verified += 1,
                Verification::Partial => counts.partial += 1,
                Verification::Unverified => counts.unverified += 1,
                Verification::NotTracked => counts.not_tracked += 1,
            }
        }
        RelationSection {
            name: relation.name.clone(),
            check: relation.check.clone(),
            direction: relation.direction,
            summary,
            rows,
        }
    }

    fn document(
        &self,
        relation: &RequiredRelation,
        slot: usize,
        records: &mut RecordCache,
    ) -> RowDocument {
        let doc = self.corpus.doc(slot);
        let record = relation.record_keys.as_deref().and_then(|keys| {
            records
                .entry(slot)
                .or_insert_with(|| {
                    crate::validate_document::document_record(
                        self.registry,
                        doc.raw(),
                        self.corpus.bundle_package(),
                    )
                })
                .as_ref()?
                .select(keys)
        });
        let member = self.corpus.member_of(slot);
        let criteria = self
            .standing
            .get(member)
            .and_then(|by_path| by_path.get(&relative_path(self.members[member].root, &doc.path)))
            .copied()
            .unwrap_or_default();
        RowDocument {
            id: doc.id.clone(),
            path: relative_path(self.members[member].root, &doc.path),
            archetype: doc.concept_type().map(str::to_string),
            repo: self.corpus.member_identity(member).map(str::to_string),
            verification: criteria.verification(),
            criteria,
            record,
        }
    }

    fn row(
        &self,
        relation: &RequiredRelation,
        edges: &RelationEdges,
        slot: usize,
        value: Option<&serde_json::Value>,
        records: &mut RecordCache,
    ) -> RelationRow {
        let corpus = self.corpus;
        let accepted_kinds: BTreeSet<&str> = relation.to.iter().map(String::as_str).collect();
        let kind_of = |slot: usize| corpus.doc(slot).concept_type().unwrap_or("");
        let accepts =
            |slot: usize| accepted_kinds.is_empty() || accepted_kinds.contains(kind_of(slot));
        let on = self.context.evaluation_date;
        let selected = |slot: usize| {
            relation
                .to_selector
                .as_ref()
                .is_none_or(|selector| holds_selected(corpus.doc(slot), selector))
                && passes_to_require(corpus, Some(slot), relation, on)
        };

        let mut resolved: BTreeMap<LinkKey, (usize, BTreeSet<String>)> = BTreeMap::new();
        let mut dangling: BTreeSet<(String, String)> = BTreeSet::new();
        let mut mismatched: BTreeMap<LinkKey, KindMismatchEntry> = BTreeMap::new();
        let key_of = |slot: usize, verb: &str| -> LinkKey {
            let member = corpus.member_of(slot);
            (
                corpus.member_identity(member).map(str::to_string),
                corpus.doc(slot).id.clone(),
                verb.to_string(),
            )
        };

        let names_mismatch = names_kind_mismatch(relation);
        let seen = edges.matches(relation.direction, slot);
        let entry = |other: usize, field: String, reason: Option<String>| {
            let value = corpus
                .doc(other)
                .frontmatter()
                .and_then(|fm| fm.get(&field))
                .cloned();
            ToRejectedEntry {
                id: corpus.doc(other).id.clone(),
                repo: corpus
                    .member_identity(corpus.member_of(other))
                    .map(str::to_string),
                field,
                value,
                reason,
            }
        };
        let to_where_field = relation
            .to_selector
            .as_ref()
            .map(|selector| selector.field().to_string())
            .unwrap_or_default();
        let mut to_rejected: Vec<ToRejectedEntry> = rejected_by_to_where(corpus, relation, &seen)
            .into_iter()
            .map(|(other, _)| entry(other, to_where_field.clone(), None))
            .chain(
                excluded_by_to_require(corpus, relation, &seen, on)
                    .into_iter()
                    .map(|(other, field, why)| entry(other, field, Some(why.to_string()))),
            )
            .collect();
        // Each source is ordered; the row orders both together.
        to_rejected.sort_by(|a, b| (&a.repo, &a.id).cmp(&(&b.repo, &b.id)));
        for found in &seen {
            let reading = found.reading;
            match found.counterpart {
                Some(other) if accepts(other) && selected(other) => {
                    resolved
                        .entry(key_of(other, &reading.verb))
                        .or_insert_with(|| (other, BTreeSet::new()))
                        .1
                        .extend(reading.criteria.iter().cloned());
                }
                // Only the obliged document's own outgoing edge names a wrong
                // kind; under `incoming` a wrong-kind source is not a link and
                // not a mismatch (FR-085-AC-25).
                Some(other) if names_mismatch && found.outgoing && !accepts(other) => {
                    let member = corpus.member_of(other);
                    mismatched.insert(
                        key_of(other, &reading.verb),
                        KindMismatchEntry {
                            id: corpus.doc(other).id.clone(),
                            repo: corpus.member_identity(member).map(str::to_string),
                            archetype: corpus.doc(other).concept_type().map(str::to_string),
                            verb: reading.verb.clone(),
                            accepted: relation.to.clone(),
                        },
                    );
                }
                Some(_) => {}
                None => {
                    if let Some(reference) = &reading.reference {
                        dangling.insert((reference.clone(), reading.verb.clone()));
                    }
                }
            }
        }

        // `to: []` makes the verb alone the contract, so a dangling edge is
        // also listed as a link, never as a tracked document.
        let mut linked: Vec<LinkedEntry> = resolved
            .into_iter()
            .map(|((_, _, verb), (other, ids))| LinkedEntry::Resolved {
                document: self.document(relation, other, records),
                verb,
                realized_criteria: (self.linking == Linking::Join)
                    .then(|| ids.into_iter().collect()),
            })
            .collect();
        // A relation with `to_where` is never satisfied by a dangling edge, so
        // it is not listed as a link either.
        if relation.to.is_empty()
            && relation.to_selector.is_none()
            && relation.to_require.is_empty()
        {
            linked.extend(
                dangling
                    .iter()
                    .map(|(reference, verb)| LinkedEntry::Dangling {
                        reference: reference.clone(),
                        verb: verb.clone(),
                    }),
            );
        }

        let document = self.document(relation, slot, records);
        let mut tracked: BTreeMap<(Option<String>, String), Verification> = BTreeMap::new();
        let mut track = |doc: &RowDocument| {
            if doc.verification != Verification::NotTracked {
                tracked.insert((doc.repo.clone(), doc.id.clone()), doc.verification);
            }
        };
        track(&document);
        for entry in &linked {
            if let LinkedEntry::Resolved { document, .. } = entry {
                track(document);
            }
        }
        let verification = aggregate(tracked.values().copied());

        RelationRow {
            relation: relation.name.clone(),
            check: relation.check.clone(),
            direction: relation.direction,
            selector: relation
                .selector
                .as_ref()
                .zip(value)
                .map(|(selector, value)| RowSelector {
                    field: selector.field().to_string(),
                    value: value.clone(),
                }),
            document,
            state: if is_satisfied(corpus, edges, relation, slot, on) {
                RowState::Covered
            } else {
                RowState::Uncovered
            },
            verification,
            linked,
            dangling: dangling
                .into_iter()
                .map(|(reference, verb)| DanglingEntry { reference, verb })
                .collect(),
            kind_mismatch: mismatched.into_values().collect(),
            to_rejected,
        }
    }
}

/// `verified` when all are, `unverified` when none is `verified` or `partial`,
/// `partial` otherwise, `not-tracked` for no tracked document.
fn aggregate(tracked: impl Iterator<Item = Verification>) -> Verification {
    let statuses: Vec<Verification> = tracked.collect();
    if statuses.is_empty() {
        Verification::NotTracked
    } else if statuses.iter().all(|s| *s == Verification::Verified) {
        Verification::Verified
    } else if statuses.iter().all(|s| *s == Verification::Unverified) {
        Verification::Unverified
    } else {
        Verification::Partial
    }
}
