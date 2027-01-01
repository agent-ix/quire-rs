//! The edges a declared relation matches (FR-058 CR-416, CR-417).
//!
//! The edge set of the corpus records every edge as authored (FR-026, FR-041).
//! A relation does not match them as authored. It reads each one in the
//! orientation the relation lists:
//!
//! * an edge authored with the counterpart label of a listed verb is read from
//!   the opposite end, through the registry's inverse index (CR-416);
//! * a dangling edge whose target is an acceptance-criterion id minted by one
//!   document of the target's member is read as an edge to that document, with
//!   the criterion id kept on the reading (CR-417);
//! * a `## Relationships` row is read as an edge beside the frontmatter ones
//!   (FR-058-AC-54, AC-55, FR-096-AC-31), and so is an item of a link column of the typed
//!   `## Properties` table (FR-058-AC-56).
//!
//! Nothing here is engine knowledge: the verbs come from the relation, the
//! counterparts from the inverse index, and the criterion ids from the trace
//! targets an `obligations:` source names. The edge set, its resolution and
//! its `Dangling` classification are not touched.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;

use super::declared_tables::{
    mint, plain_tables, trim_marks, ExcludeSet, ScanContext, ScannedRow, ScannedTable,
};
use super::resolve::{extract_target_id, is_single_reference, Edge, Resolution};
use super::spec::{artifact_key, Spec};
use super::walk::LoadedDocument;
use crate::ast::QuireDocument;
use crate::registry::Registry;
use crate::semantic::field_links::{declares_field_links, stated_links};
use crate::semantic::properties::PROPERTIES_SECTION;
use crate::semantic::{RelationVocabulary, RELATIONSHIPS_TOKEN};
use crate::traceability::{
    Concerns, EdgeCondition, EdgeSide, RelationDirection, RequiredRelation, SectionNames,
    TraceTarget, TraceabilityModel,
};

/// The section whose rows state edges (FR-076).
const RELATIONSHIPS_SECTION: &str = "Relationships";

/// Whether any declaration of `model` reads edges by verb.
fn reads_edges(model: &TraceabilityModel) -> bool {
    !(model.required_relations.is_empty()
        && model.acyclic_edges.is_empty()
        && model.field_consistency.is_empty()
        && model.field_limits.is_empty()
        && model.row_order.is_empty()
        && model.link_agreement.is_empty()
        && model.single_owner.is_empty()
        && model.described_fields.is_empty())
}

/// The `object` type `doc` states.
fn object_type(doc: &LoadedDocument) -> Option<&str> {
    doc.frontmatter()?.get("object")?.as_str()
}

/// Whether the rows of `doc`'s `## Relationships` table state its links: its
/// object type belongs to a semantic module that declares the mapping.
fn states_rows(doc: &LoadedDocument, registry: &Registry) -> bool {
    object_type(doc)
        .and_then(|object| registry.archetype(object))
        .and_then(|archetype| registry.semantic_module(&archetype.module))
        .is_some_and(|module| module.mappings.iter().any(|m| m == RELATIONSHIPS_TOKEN))
}

/// The rows of `doc`'s `## Relationships` tables, with the rows a blank line or
/// a line of text has cut off from their table.
pub(crate) fn relationship_rows(doc: &QuireDocument, path: &Path) -> Vec<ScannedRow> {
    let section = SectionNames::from(RELATIONSHIPS_SECTION);
    let found = plain_tables(doc, path, &section);
    let tables = found
        .tables
        .into_iter()
        .flat_map(|(_, _, table)| match table {
            ScannedTable::Table { rows, .. } => rows,
            ScannedTable::NoTable => Vec::new(),
        });
    tables
        .chain(found.unread.into_iter().filter_map(|unread| unread.row))
        .collect()
}

/// The edges the corpus states as `## Relationships` rows. Each target is
/// looked up as a frontmatter target is; whether the row is well formed is
/// document validation's concern.
#[implements("FR-058-AC-53", "FR-058-AC-54", "FR-058-AC-55", "FR-096-AC-31")]
fn row_edges(spec: &Spec, registry: &Registry) -> Vec<Edge> {
    let mut edges = Vec::new();
    for slot in (0..spec.member_count()).flat_map(|member| spec.member_slots(member)) {
        let doc = spec.doc(slot);
        // The raw text is searched first: most documents hold no such section,
        // and reading one parses its body.
        if !doc.raw().contains(RELATIONSHIPS_SECTION) || !states_rows(doc, registry) {
            continue;
        }
        for row in relationship_rows(doc.body(), &doc.path) {
            let cell = |column| trim_marks(row.cell_raw(column).unwrap_or_default());
            let (verb, reference) = (cell("Verb"), cell("Target"));
            if verb.is_empty() || reference.is_empty() {
                continue;
            }
            edges.push(stated_edge(spec, slot, doc, verb, reference));
        }
    }
    edges
}

/// The edge `doc` states in its body by `verb` toward `reference`, looked up as
/// a frontmatter target is.
fn stated_edge(
    spec: &Spec,
    slot: usize,
    doc: &LoadedDocument,
    verb: &str,
    reference: &str,
) -> Edge {
    let member = spec.member_of(slot);
    // Anything but one reference is dangling under its whole text.
    let single = is_single_reference(reference);
    let target_slot = single
        .then(|| spec.reference_slot(member, reference))
        .flatten();
    let target = if single {
        extract_target_id(reference)
    } else {
        reference
    };
    Edge {
        source: artifact_key(doc),
        target: target.to_string(),
        edge_type: verb.to_string(),
        resolution: if target_slot.is_some() {
            Resolution::Resolved
        } else {
            Resolution::Dangling
        },
        authorities: Vec::new(),
        source_repo: spec.member_identity(member).map(str::to_string),
        target_repo: target_slot
            .and_then(|target| spec.member_identity(spec.member_of(target)))
            .map(str::to_string),
        references: vec![reference.to_string()],
        authored_relationship: true,
        source_slot: slot,
        target_slot,
    }
}

/// The edges the corpus states in the link columns of typed `## Properties`
/// tables (FR-075 CR-002): one for each item of a cell, from the document that
/// holds the field, with the name of the field. Whether a cell is well formed is
/// document validation's concern.
#[implements("FR-058-AC-56", "FR-096-AC-30")]
fn field_link_edges(spec: &Spec, registry: &Registry) -> Vec<(String, Edge)> {
    // The vocabulary of each object type whose module declares the mapping.
    let mut vocabularies: BTreeMap<&str, Option<RelationVocabulary>> = BTreeMap::new();
    let mut edges = Vec::new();
    for slot in (0..spec.member_count()).flat_map(|member| spec.member_slots(member)) {
        let doc = spec.doc(slot);
        let Some(object) = object_type(doc) else {
            continue;
        };
        let vocabulary = vocabularies.entry(object).or_insert_with(|| {
            let archetype = registry.archetype(object)?;
            let module = registry.semantic_module(&archetype.module)?;
            declares_field_links(&module.mappings)
                .then(|| RelationVocabulary::from_registry(registry, archetype))
        });
        let Some(vocabulary) = vocabulary.as_ref() else {
            continue;
        };
        if doc.raw().contains(PROPERTIES_SECTION) {
            let links = stated_links(doc.raw(), vocabulary);
            edges.extend(links.into_iter().map(|link| {
                let edge = stated_edge(spec, slot, doc, &link.verb, &link.item);
                (link.field, edge)
            }));
        }
    }
    edges
}

/// The edges a declaration reads: the corpus edge set and the edges stated in
/// the body, as rows or in link columns.
#[derive(Clone, Copy)]
struct Authored<'a> {
    spec: &'a Spec,
    rows: &'a [Edge],
}

impl<'a> Authored<'a> {
    fn iter(self) -> impl Iterator<Item = &'a Edge> {
        self.spec.corpus_edges().iter().chain(self.rows)
    }
}

/// Who minted a criterion id within one member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// Exactly one document of the member.
    One(usize),
    /// Two or more documents: the id names no single document.
    Many,
}

/// The acceptance-criterion ids the loaded modules mint, per corpus member.
///
/// A criterion id is an id minted by a trace target an `obligations:` source
/// names (the source's `target:`). With no such source the index is empty and
/// every edge to such an id stays dangling.
#[derive(Debug, Default)]
pub(crate) struct CriterionIndex {
    by_member: Vec<BTreeMap<String, Owner>>,
}

impl CriterionIndex {
    /// Mint the criterion ids of every member of `spec`. `roots` holds each
    /// member's repository root in member order; a member without one reads
    /// the first.
    fn build(authored: Authored<'_>, registry: &Registry, roots: &[&Path]) -> Self {
        let spec = authored.spec;
        let Some(model) = registry.traceability() else {
            return Self::default();
        };
        let targets: Vec<&TraceTarget> = model
            .obligations
            .iter()
            .filter_map(|source| source.target.as_deref())
            .filter_map(|name| model.target(name))
            .collect();
        // Only a dangling edge is ever read through a criterion id.
        let any_dangling = authored
            .iter()
            .any(|edge| edge.resolution == Resolution::Dangling);
        if targets.is_empty() || !any_dangling {
            return Self::default();
        }
        let model_exclude = ExcludeSet::compile_validated(&model.exclude);
        let mut by_member = Vec::with_capacity(spec.member_count());
        for member in 0..spec.member_count() {
            let mut ids: BTreeMap<String, Owner> = BTreeMap::new();
            if let Some(root) = roots.get(member).or_else(|| roots.first()) {
                let view = spec.member_view(member);
                let mut slots: BTreeMap<&Path, usize> = BTreeMap::new();
                for slot in spec.member_slots(member) {
                    slots.entry(spec.doc(slot).path.as_path()).or_insert(slot);
                }
                let mut ctx = ScanContext::default();
                for target in &targets {
                    for minted in mint(&view, root, target, &model_exclude, &mut ctx) {
                        let Some(&slot) = slots.get(minted.path.as_path()) else {
                            continue;
                        };
                        ids.entry(minted.id)
                            .and_modify(|owner| {
                                if *owner != Owner::One(slot) {
                                    *owner = Owner::Many;
                                }
                            })
                            .or_insert(Owner::One(slot));
                    }
                }
            }
            by_member.push(ids);
        }
        Self { by_member }
    }

    /// The document that minted `id`, when `reference` (authored in a document
    /// of `source_member`) is looked up in a member where exactly one document
    /// minted it.
    fn owner(&self, spec: &Spec, source_member: usize, reference: &str, id: &str) -> Option<usize> {
        if self.by_member.is_empty() {
            return None;
        }
        let member = spec.reference_member(source_member, reference)?;
        match self.by_member.get(member)?.get(id)? {
            Owner::One(slot) => Some(*slot),
            Owner::Many => None,
        }
    }

    /// Whether every spelling of the dangling `edge` reads as an edge to a
    /// criterion's document, so it is not a dangling reference (FR-038 CR-418).
    pub(crate) fn reads_every_spelling(&self, spec: &Spec, edge: &Edge) -> bool {
        edge.resolution == Resolution::Dangling
            && spellings(edge).all(|reference| {
                self.owner(
                    spec,
                    spec.member_of(edge.source_slot),
                    reference,
                    &edge.target,
                )
                .is_some()
            })
    }
}

/// The spellings of an edge's target as authored.
fn spellings(edge: &Edge) -> impl Iterator<Item = &str> {
    let authored: &[String] = &edge.references;
    let fallback = authored.is_empty().then_some(edge.target.as_str());
    authored.iter().map(String::as_str).chain(fallback)
}

/// One end of an authored edge, as a relation reads it.
enum End {
    /// A document, with the criterion ids the edge named to reach it.
    Doc(usize, BTreeSet<String>),
    /// Nothing loaded, with the target as authored.
    Absent(String),
}

/// The ends an authored edge reaches.
fn ends_of(spec: &Spec, criteria: &CriterionIndex, edge: &Edge) -> Vec<End> {
    if let Some(target) = edge.target_slot {
        return vec![End::Doc(target, BTreeSet::new())];
    }
    let source_member = spec.member_of(edge.source_slot);
    let mut owned: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut ends = Vec::new();
    for reference in spellings(edge) {
        match criteria.owner(spec, source_member, reference, &edge.target) {
            Some(owner) => {
                owned.entry(owner).or_default().insert(edge.target.clone());
            }
            None => ends.push(End::Absent(reference.to_string())),
        }
    }
    ends.extend(owned.into_iter().map(|(slot, ids)| End::Doc(slot, ids)));
    ends
}

/// One edge as a relation reads it: `source` has `verb` toward `target`.
#[derive(Debug, Clone)]
pub(crate) struct Reading {
    /// The source end; `None` when an inverse-authored edge names an absent
    /// document.
    pub(crate) source: Option<usize>,
    /// The target end; `None` when the edge names an absent document.
    pub(crate) target: Option<usize>,
    /// The verb the relation lists, not the one authored.
    pub(crate) verb: String,
    /// The criterion ids the authored edges named to reach the document.
    pub(crate) criteria: BTreeSet<String>,
    /// The absent end as authored.
    pub(crate) reference: Option<String>,
    /// The target as a finding names it.
    pub(crate) authored: String,
}

/// A reading seen from one obliged document.
pub(crate) struct Match<'a> {
    pub(crate) reading: &'a Reading,
    /// The document at the other end; `None` when it is absent.
    pub(crate) counterpart: Option<usize>,
    /// Whether the obliged document is the reading's source.
    pub(crate) outgoing: bool,
}

/// The counterpart label of `verb` in the inverse index: the forward verb when
/// `verb` is an inverse label, else the label that inverse index maps to
/// `verb`. A verb the index relates to nothing has none.
fn counterpart<'a>(inverse: &'a BTreeMap<String, String>, verb: &'a str) -> Option<&'a str> {
    if let Some(forward) = inverse.get(verb) {
        return Some(forward.as_str());
    }
    inverse
        .iter()
        .find(|(_, forward)| forward.as_str() == verb)
        .map(|(label, _)| label.as_str())
}

/// Which way a relation reads an authored edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Orientation {
    /// Source to target, as authored.
    AsAuthored,
    /// From the opposite end: the authored label is the counterpart of the
    /// listed verb.
    Reversed,
}

/// Every edge a relation matches, read in the orientation it lists.
#[derive(Debug)]
pub(crate) struct RelationEdges {
    readings: Vec<Reading>,
    by_source: BTreeMap<usize, Vec<usize>>,
    by_target: BTreeMap<usize, Vec<usize>>,
    /// The documents some `when_any` condition of the relation holds for;
    /// empty for a declaration without one.
    in_scope: BTreeSet<usize>,
}

/// The documents some condition of a `when_any` holds for: an edge of the
/// condition's verb and direction to or from a loaded document of one of its
/// `other` kinds. A dangling edge holds no condition.
fn in_scope(authored: Authored<'_>, conditions: &[EdgeCondition]) -> BTreeSet<usize> {
    let mut slots = BTreeSet::new();
    if conditions.is_empty() {
        return slots;
    }
    let is_kind = |slot: usize, kinds: &[String]| {
        let kind = authored.spec.doc(slot).concept_type();
        kinds.iter().any(|name| Some(name.as_str()) == kind)
    };
    for edge in authored.iter() {
        let Some(target) = edge.target_slot else {
            continue;
        };
        for condition in conditions.iter().filter(|c| c.verb() == edge.edge_type) {
            let (holder, other) = match condition.direction() {
                EdgeSide::Incoming => (target, edge.source_slot),
                EdgeSide::Outgoing => (edge.source_slot, target),
            };
            if is_kind(other, condition.other()) {
                slots.insert(holder);
            }
        }
    }
    slots
}

impl RelationEdges {
    fn new(
        authored: Authored<'_>,
        registry: &Registry,
        criteria: &CriterionIndex,
        relation: &RequiredRelation,
    ) -> Self {
        Self {
            in_scope: in_scope(authored, &relation.when_any),
            ..Self::over_verbs(authored, registry, criteria, &relation.edges)
        }
    }

    /// Whether a `when_any` condition of the relation holds for `slot`.
    pub(crate) fn holds_condition(&self, slot: usize) -> bool {
        self.in_scope.contains(&slot)
    }

    /// The edges that carry any of `verbs`, read in the orientation each is
    /// listed (the one reader behind a relation and a field-consistency hop).
    fn over_verbs(
        authored: Authored<'_>,
        registry: &Registry,
        criteria: &CriterionIndex,
        verbs: &[String],
    ) -> Self {
        let spec = authored.spec;
        let inverse = registry.inverse_index();
        // A pair listed by both labels is read one way only, as its forward
        // verb: reading it both ways would count one edge between one pair
        // twice and accept edges listing only one label does not.
        let listed: Vec<&String> = verbs
            .iter()
            .filter(|verb| {
                inverse
                    .get(verb.as_str())
                    .is_none_or(|forward| !verbs.contains(forward))
            })
            .collect();
        // Authored label -> (listed verb, orientation).
        let mut forms: BTreeMap<&str, Vec<(&str, Orientation)>> = BTreeMap::new();
        for verb in listed {
            forms
                .entry(verb)
                .or_default()
                .push((verb, Orientation::AsAuthored));
            if let Some(label) = counterpart(inverse, verb) {
                forms
                    .entry(label)
                    .or_default()
                    .push((verb, Orientation::Reversed));
            }
        }

        type Key = (Option<usize>, Option<usize>, String, Option<String>);
        let mut merged: BTreeMap<Key, Reading> = BTreeMap::new();
        for edge in authored.iter() {
            let Some(forms) = forms.get(edge.edge_type.as_str()) else {
                continue;
            };
            for end in ends_of(spec, criteria, edge) {
                for &(verb, orientation) in forms {
                    let (source, target, ids, reference, authored) = match (&end, orientation) {
                        (End::Doc(slot, ids), Orientation::AsAuthored) => (
                            Some(edge.source_slot),
                            Some(*slot),
                            ids.clone(),
                            None,
                            edge.target.clone(),
                        ),
                        (End::Doc(slot, ids), Orientation::Reversed) => (
                            Some(*slot),
                            Some(edge.source_slot),
                            ids.clone(),
                            None,
                            spec.doc(edge.source_slot).id.clone(),
                        ),
                        (End::Absent(reference), Orientation::AsAuthored) => (
                            Some(edge.source_slot),
                            None,
                            BTreeSet::new(),
                            Some(reference.clone()),
                            edge.target.clone(),
                        ),
                        (End::Absent(reference), Orientation::Reversed) => (
                            None,
                            Some(edge.source_slot),
                            BTreeSet::new(),
                            Some(reference.clone()),
                            edge.target.clone(),
                        ),
                    };
                    merged
                        .entry((source, target, verb.to_string(), reference.clone()))
                        .and_modify(|reading| reading.criteria.extend(ids.iter().cloned()))
                        .or_insert(Reading {
                            source,
                            target,
                            verb: verb.to_string(),
                            criteria: ids,
                            reference,
                            authored,
                        });
                }
            }
        }

        let readings: Vec<Reading> = merged.into_values().collect();
        let mut by_source: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut by_target: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (index, reading) in readings.iter().enumerate() {
            if let Some(source) = reading.source {
                by_source.entry(source).or_default().push(index);
            }
            if let Some(target) = reading.target {
                by_target.entry(target).or_default().push(index);
            }
        }
        Self {
            readings,
            by_source,
            by_target,
            in_scope: BTreeSet::new(),
        }
    }

    /// The readings the relation matches at `slot` in `direction`.
    pub(crate) fn matches(&self, direction: RelationDirection, slot: usize) -> Vec<Match<'_>> {
        let indices = |index: &BTreeMap<usize, Vec<usize>>| -> Vec<usize> {
            index.get(&slot).cloned().unwrap_or_default()
        };
        let mut out = Vec::new();
        if direction != RelationDirection::Incoming {
            out.extend(indices(&self.by_source).into_iter().map(|i| {
                let reading = &self.readings[i];
                Match {
                    reading,
                    counterpart: reading.target,
                    outgoing: true,
                }
            }));
        }
        if direction != RelationDirection::Outgoing {
            out.extend(indices(&self.by_target).into_iter().map(|i| {
                let reading = &self.readings[i];
                Match {
                    reading,
                    counterpart: reading.source,
                    outgoing: false,
                }
            }));
        }
        out
    }
}

/// Everything a relation check reads beyond the corpus, built once per corpus
/// rather than per relation per member view.
#[derive(Debug, Default)]
pub(crate) struct RelationContext {
    /// The edges stated in document bodies: `## Relationships` rows and link
    /// columns (FR-058).
    rows: Vec<Edge>,
    criteria: CriterionIndex,
    edges: BTreeMap<String, RelationEdges>,
    /// Resolved edge graph read by generic flow-rule paths (FR-096).
    pub(crate) flow_edges: super::flow_rules::FlowEdges,
    /// The hops of each `field_consistency` entry (FR-091), by entry name.
    hops: BTreeMap<String, FieldHops>,
    /// The `link` of each `field_limits` entry that has one (FR-107).
    limit_links: BTreeMap<String, RelationEdges>,
    /// The `after` link of each `row_order` entry (FR-108).
    order_links: BTreeMap<String, RelationEdges>,
    /// The links of each `link_agreement` entry (FR-109).
    agreement_links: BTreeMap<String, AgreementLinks>,
    /// The `link` of each `single_owner` entry (FR-111).
    owner_links: BTreeMap<String, RelationEdges>,
    /// The links of each `described_fields` entry (FR-112).
    description_links: BTreeMap<String, DescriptionLinks>,
    /// What the fields of each document link to, by its slot. Read only for
    /// `described_fields`.
    field_links: BTreeMap<usize, FieldLinks>,
    /// The findings of each `single_owner` entry over the whole corpus, which
    /// are the same in every view. The validation of a corpus fills them in.
    pub(crate) owner_findings: BTreeMap<String, OwnerFindings>,
    /// Each member's repository root, in member order.
    roots: Vec<PathBuf>,
    /// The run's evaluation date, read once (FR-105).
    pub(crate) evaluation_date: Option<crate::traceability::EvaluationDate>,
}

/// The edges a `field_consistency` entry reads: the optional `via` hop and the
/// `edges` hop.
#[derive(Debug)]
pub(crate) struct FieldHops {
    pub(crate) via: Option<RelationEdges>,
    pub(crate) target: RelationEdges,
}

/// The edges a `link_agreement` entry reads. `reaches` is absent when the
/// entry reads a table instead.
#[derive(Debug)]
pub(crate) struct AgreementLinks {
    pub(crate) subject: RelationEdges,
    /// One for each step of `link`.
    pub(crate) link: Vec<RelationEdges>,
    pub(crate) reaches: Option<RelationEdges>,
}

/// The links of the fields of one document: the verb and the record of each item
/// of a link column, by the name of the field. The record is `None` when nothing
/// loaded answers to the item.
pub(crate) type FieldLinks = BTreeMap<String, Vec<(String, Option<usize>)>>;

/// The edges a `described_fields` entry reads.
#[derive(Debug)]
pub(crate) struct DescriptionLinks {
    /// One for each step of `link`.
    pub(crate) link: Vec<RelationEdges>,
    /// The edges that the describing records state of themselves, without
    /// those of their own fields.
    pub(crate) own: RelationEdges,
}

/// The target and the message of each finding of a `single_owner` entry, by the
/// slot of the owner that reports it.
pub(crate) type OwnerFindings = BTreeMap<usize, Vec<(String, String)>>;

impl RelationContext {
    /// Read every declared relation's edges. `roots` is each member's
    /// repository root, in member order.
    pub(crate) fn build(spec: &Spec, registry: &Registry, roots: &[&Path]) -> Self {
        let model = registry.traceability();
        let relates = model.is_some_and(reads_edges);
        let flows = model.is_some_and(|model| !model.flow_rules.is_empty());
        let mut rows = Vec::new();
        // How many of `rows` a document states of itself; the others belong to
        // the fields in `fields`.
        let mut stated = 0;
        let mut fields = Vec::new();
        if relates || flows {
            rows.extend(row_edges(spec, registry));
            stated = rows.len();
            for (field, edge) in field_link_edges(spec, registry) {
                fields.push(field);
                rows.push(edge);
            }
        }
        let flow_edges = super::flow_rules::FlowEdges::build(spec, registry, &rows);
        let authored = Authored { spec, rows: &rows };
        let criteria = CriterionIndex::build(authored, registry, roots);
        let mut field_links: BTreeMap<usize, FieldLinks> = BTreeMap::new();
        if model.is_some_and(|model| !model.described_fields.is_empty()) {
            for (field, edge) in fields.into_iter().zip(&rows[stated..]) {
                let of_document = field_links.entry(edge.source_slot).or_default();
                let links = of_document.entry(field).or_default();
                for end in ends_of(spec, &criteria, edge) {
                    let record = match end {
                        End::Doc(slot, _) => Some(slot),
                        End::Absent(_) => None,
                    };
                    links.push((edge.edge_type.clone(), record));
                }
            }
        }
        let edges = registry
            .traceability()
            .map(|model| {
                model
                    .required_relations
                    .iter()
                    .map(|relation| {
                        (
                            relation.name.clone(),
                            RelationEdges::new(authored, registry, &criteria, relation),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let hops = registry
            .traceability()
            .map(|model| {
                model
                    .field_consistency
                    .iter()
                    .map(|rule| {
                        let via = rule.via.as_ref().map(|via| {
                            RelationEdges::over_verbs(authored, registry, &criteria, &via.edges)
                        });
                        let target =
                            RelationEdges::over_verbs(authored, registry, &criteria, &rule.edges);
                        (rule.name.clone(), FieldHops { via, target })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let linked =
            |edges: &[String]| RelationEdges::over_verbs(authored, registry, &criteria, edges);
        let of_itself = Authored {
            spec,
            rows: &rows[..stated],
        };
        let description_links = model
            .into_iter()
            .flat_map(|model| &model.described_fields)
            .map(|rule| {
                let links = DescriptionLinks {
                    link: rule.link.iter().map(|step| linked(&step.edges)).collect(),
                    own: RelationEdges::over_verbs(of_itself, registry, &criteria, &rule.edges),
                };
                (rule.name.clone(), links)
            })
            .collect();
        let (limit_links, order_links, agreement_links, owner_links) = registry
            .traceability()
            .map(|model| {
                let limits = model.field_limits.iter().filter_map(|rule| {
                    Some((rule.name.clone(), linked(&rule.link.as_ref()?.edges)))
                });
                let orders = model
                    .row_order
                    .iter()
                    .map(|rule| (rule.name.clone(), linked(&rule.after.edges)));
                let agreements = model.link_agreement.iter().map(|rule| {
                    let links = AgreementLinks {
                        subject: linked(&rule.subject.edges),
                        link: rule.link.iter().map(|step| linked(&step.edges)).collect(),
                        reaches: match &rule.concerns {
                            Concerns::Reaches(link) => Some(linked(&link.edges)),
                            Concerns::Lists(_) => None,
                        },
                    };
                    (rule.name.clone(), links)
                });
                let owners = model
                    .single_owner
                    .iter()
                    .map(|rule| (rule.name.clone(), linked(&rule.link.edges)));
                (
                    limits.collect(),
                    orders.collect(),
                    agreements.collect(),
                    owners.collect(),
                )
            })
            .unwrap_or_default();
        Self {
            criteria,
            edges,
            flow_edges,
            hops,
            limit_links,
            order_links,
            agreement_links,
            owner_links,
            description_links,
            field_links,
            owner_findings: BTreeMap::new(),
            roots: roots.iter().map(|root| root.to_path_buf()).collect(),
            rows,
            evaluation_date: registry.evaluation_date(),
        }
    }

    /// The hops of the `field_consistency` entry `name`.
    pub(crate) fn hops_for(&self, name: &str) -> Option<&FieldHops> {
        self.hops.get(name)
    }

    /// The edges of the `link` of the `field_limits` entry `name`.
    pub(crate) fn limit_link(&self, name: &str) -> Option<&RelationEdges> {
        self.limit_links.get(name)
    }

    /// The edges of the `after` link of the `row_order` entry `name`.
    pub(crate) fn order_link(&self, name: &str) -> Option<&RelationEdges> {
        self.order_links.get(name)
    }

    /// The links of the `link_agreement` entry `name`.
    pub(crate) fn agreement_links(&self, name: &str) -> Option<&AgreementLinks> {
        self.agreement_links.get(name)
    }

    /// The edges of the `link` of the `single_owner` entry `name`.
    pub(crate) fn owner_link(&self, name: &str) -> Option<&RelationEdges> {
        self.owner_links.get(name)
    }

    /// The links of the `described_fields` entry `name`.
    pub(crate) fn description_links(&self, name: &str) -> Option<&DescriptionLinks> {
        self.description_links.get(name)
    }

    /// The links of the fields of the document at `slot` (FR-112).
    pub(crate) fn field_links(&self, slot: usize) -> Option<&FieldLinks> {
        self.field_links.get(&slot)
    }

    /// The repository root of `member`; a member without one has the first.
    pub(crate) fn root_of(&self, member: usize) -> Option<&Path> {
        let root = self.roots.get(member).or_else(|| self.roots.first());
        root.map(PathBuf::as_path)
    }

    /// The edges stated in document bodies, across the whole corpus.
    pub(crate) fn rows(&self) -> &[Edge] {
        &self.rows
    }

    /// Whether every spelling of the dangling `edge` reads as an edge to a
    /// criterion's document (FR-038 CR-418).
    pub(crate) fn reads_every_spelling(&self, spec: &Spec, edge: &Edge) -> bool {
        self.criteria.reads_every_spelling(spec, edge)
    }

    /// The edges `relation` matches.
    pub(crate) fn edges_for(&self, relation: &RequiredRelation) -> Option<&RelationEdges> {
        self.edges.get(&relation.name)
    }
}
