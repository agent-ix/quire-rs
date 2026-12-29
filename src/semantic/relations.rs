//! Relationships extraction (FR-076, quoin FR-104): the `## Relationships`
//! `Name | Verb | Target | Multiplicity` table to semantic-core
//! `RelationDecl[]`, gated by the `relationships` mapping token and checked
//! against the FR-040 edge registry the caller supplies.
//!
//! The embedded semantic-core has no `name` or `sourceSpan` on `RelationDecl`, so
//! each row is extracted as an [`ExtractedRelation`] and split into the
//! `relations` / `relationSources` pair only at the record boundary
//! ([`ExtractedRelation::split`]). When `agent-ix/filament-core-data#155`
//! moves both onto `RelationDecl`, that split is the one place to change.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::clauses::SourceLocus;
use super::context::SemanticContext;
use super::contract::SemanticSeverity;
use super::decl::{is_identifier, Multiplicity};
use super::model::{entry_errors, line_span, row_outside_table, ModelFeature, Section};
use super::properties::{map_multiplicity, strip_ticks};
use super::scan::{blocks_in, level2_headings, lines, rows_outside, Block, Table};
use super::target::{is_id_segment, resolve_target, OwnArtifact, Target, Unresolved};
use super::{KindAvailability, SemanticDiagnostic};
use crate::extract::locator::{Locator, LocatorPrimitive};
use crate::ix_ref::IxRef;
use crate::loader::compile::CompiledArchetype;
use crate::registry::Registry;
use crate::vocab::{target_satisfies, AllowedLinks, EdgeCategory, EdgeTypeDef, InverseIndex};

/// The `semantic.mappings` token that declares relationships extraction.
pub const RELATIONSHIPS_TOKEN: &str = "relationships";

/// The section heading the table is read under.
const SECTION: &str = "Relationships";

/// The one table header, in order.
const COLUMNS: [&str; 4] = ["Name", "Verb", "Target", "Multiplicity"];
const SOURCE_MULTIPLICITY: &str = "Source Multiplicity";
/// Opt in to the complete semantic-core 0.5.0 relationship carrier.
pub const LOCATED_RELATIONSHIPS_TOKEN: &str = "located-relationships";

pub(crate) fn located_relationships(ctx: &SemanticContext) -> bool {
    let has = |token| ctx.module.mappings.iter().any(|mapping| mapping == token);
    has(RELATIONSHIPS_TOKEN) && has(LOCATED_RELATIONSHIPS_TOKEN)
}

pub(crate) fn owns_located_projection(ctx: &SemanticContext, key: &str) -> bool {
    let Some(schema) = ctx.relation_schema.as_ref() else {
        return false;
    };
    match key {
        "relations" => schema.declares_relations,
        "members" if ctx.object_type_name() == Some("aggregate_root") => schema.read_only_members,
        _ => ctx
            .relation_vocabulary
            .as_ref()
            .and_then(RelationVocabulary::own_allowed_links)
            .is_some_and(|links| schema.typed_keys(links).any(|typed| typed == key)),
    }
}

/// The verb whose declaration belongs to the FR-075 `generalization` mapping.
const SPECIALIZES: &str = "specializes";

#[implements("FR-076-AC-28")]
fn declares_relationship_table(ctx: &SemanticContext) -> bool {
    let Some(dsl) = &ctx.body_extraction else {
        return false;
    };
    let names_section = |primitive: &LocatorPrimitive| {
        matches!(
            primitive,
            LocatorPrimitive::TableRow { under_section: Some(section), .. } if section == SECTION
        )
    };
    dsl.yield_pattern
        .r#match
        .iter()
        .chain(&dsl.yield_pattern.per_match)
        .filter_map(|locators| locators.get(RELATIONSHIPS_TOKEN))
        .any(|locator| match locator {
            Locator::Primitive(primitive) => names_section(primitive),
            Locator::Fallback(chain) => chain.iter().any(names_section),
        })
}

/// One verb of the merged `edge_types` registry as relationships
/// extraction reads it (FR-040): its category, optional inverse label, and
/// optional composition marker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeVerb {
    pub category: EdgeCategory,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse: Option<String>,
    #[serde(default, skip_serializing_if = "crate::vocab::is_false")]
    pub composite: bool,
}

impl From<&EdgeTypeDef> for EdgeVerb {
    fn from(def: &EdgeTypeDef) -> Self {
        Self {
            category: def.category,
            inverse: def.inverse.clone(),
            composite: def.composite,
        }
    }
}

/// The registry and object-type facts relationships extraction checks rows
/// against (FR-076 Inputs). A surface that supplies none extracts under
/// `no-relation-vocabulary`; it is never an empty vocabulary.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "VocabularyWire")]
pub struct RelationVocabulary {
    object_type: Option<String>,
    edge_types: BTreeMap<String, EdgeVerb>,
    roles: BTreeMap<String, Vec<String>>,
    allowed_links: BTreeMap<String, AllowedLinks>,
    /// Inverse label → forward verb, with the FR-041 precedence of
    /// [`Registry::inverse_index`].
    inverse_forwards: BTreeMap<String, String>,
}

/// The JSON form of a [`RelationVocabulary`] (`relationVocabulary`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VocabularyWire {
    #[serde(default)]
    object_type: Option<String>,
    #[serde(default)]
    edge_types: BTreeMap<String, EdgeVerb>,
    #[serde(default)]
    roles: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    allowed_links: BTreeMap<String, AllowedLinks>,
}

impl From<VocabularyWire> for RelationVocabulary {
    fn from(wire: VocabularyWire) -> Self {
        Self::new(
            wire.object_type,
            wire.edge_types,
            wire.roles,
            wire.allowed_links,
        )
    }
}

impl RelationVocabulary {
    /// A vocabulary for the object type `object_type`: the merged
    /// `edge_types` registry, each object type's `roles`, and each object
    /// type's `allowed_links`. The inverse index is derived as the loader
    /// derives [`Registry::inverse_index`].
    pub fn new(
        object_type: Option<String>,
        edge_types: BTreeMap<String, EdgeVerb>,
        roles: BTreeMap<String, Vec<String>>,
        allowed_links: BTreeMap<String, AllowedLinks>,
    ) -> Self {
        let inverse_forwards =
            InverseIndex::derive(&edge_types, |entry| entry.inverse.as_deref()).forwards;
        Self {
            object_type,
            edge_types,
            roles,
            allowed_links,
            inverse_forwards,
        }
    }

    /// The vocabulary a loaded registry declares for artifacts of the object
    /// type `object_type`: its merged `edge_types` and inverse index, and the
    /// `roles` and `allowed_links` of every active archetype.
    pub fn from_registry(registry: &Registry, object_type: &CompiledArchetype) -> Self {
        let mut roles = BTreeMap::new();
        let mut allowed_links = BTreeMap::new();
        for arch in registry.active_archetypes() {
            roles.insert(arch.name.clone(), arch.roles().to_vec());
            allowed_links.insert(arch.name.clone(), arch.allowed_links().clone());
        }
        Self {
            object_type: Some(object_type.name.clone()),
            edge_types: registry
                .edge_types()
                .iter()
                .map(|(verb, def)| (verb.clone(), EdgeVerb::from(def)))
                .collect(),
            roles,
            allowed_links,
            inverse_forwards: registry.inverse_index().clone(),
        }
    }

    /// The forward verb whose registry entry declares `label` as its
    /// inverse, when `label` is not itself a forward verb (FR-041).
    fn forward_of_inverse(&self, label: &str) -> Option<&str> {
        self.inverse_forwards.get(label).map(String::as_str)
    }

    /// The extracting object type's name.
    pub(crate) fn object_type(&self) -> Option<&str> {
        self.object_type.as_deref()
    }

    /// The composite verbs the extracting object type's `allowed_links` admit
    /// for a target of object type `object` (quoin FR-123).
    pub(crate) fn composite_verbs_admitting(&self, object: Option<&str>) -> Vec<(&str, &EdgeVerb)> {
        let Some(links) = self.own_allowed_links() else {
            return Vec::new();
        };
        links
            .iter()
            .filter_map(|(verb, tokens)| {
                let entry = self.edge_types.get(verb).filter(|e| e.composite)?;
                tokens
                    .iter()
                    .any(|token| self.satisfies(token, object))
                    .then_some((verb.as_str(), entry))
            })
            .collect()
    }

    /// The target tokens the extracting object type allows for `verb`.
    pub(crate) fn allowed_targets(&self, verb: &str) -> Option<&[String]> {
        self.own_allowed_links()?.get(verb).map(Vec::as_slice)
    }

    /// Whether a Properties column may state `verb` (FR-075 CR-002): a
    /// registered verb the extracting object type allows, generalization
    /// excepted, which has one form of its own.
    pub(crate) fn is_field_link(&self, verb: &str) -> bool {
        verb != SPECIALIZES
            && self.edge_types.contains_key(verb)
            && self.allowed_targets(verb).is_some()
    }

    /// The extracting object type's `allowed_links`.
    fn own_allowed_links(&self) -> Option<&AllowedLinks> {
        self.allowed_links.get(self.object_type.as_deref()?)
    }

    /// The roles the object type `object` carries.
    pub(crate) fn roles_of(&self, object: &str) -> &[String] {
        self.roles.get(object).map_or(&[], Vec::as_slice)
    }

    /// FR-040 `target_satisfies`, except that an untyped target satisfies
    /// only `*` (FR-104 Rows).
    pub(crate) fn satisfies(&self, token: &str, target_object: Option<&str>) -> bool {
        match target_object {
            None => token == "*",
            Some(object) => target_satisfies(
                token,
                object,
                self.roles.get(object).map_or(&[], Vec::as_slice),
            ),
        }
    }
}

/// What an object type's resolved `data_schema` declares that typed
/// relation keys read (FR-076 Inputs): its top-level `SemanticId[]`
/// properties, and whether it declares `relations`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct RelationSchema {
    semantic_id_arrays: Vec<String>,
    declares_relations: bool,
    read_only_members: bool,
}

impl RelationSchema {
    pub(crate) fn from_data_schema(schema: &Value) -> Self {
        let properties = schema.get("properties").and_then(Value::as_object);
        Self {
            semantic_id_arrays: properties
                .into_iter()
                .flatten()
                .filter(|(_, property)| is_semantic_id_array(property))
                .map(|(key, _)| key.clone())
                .collect(),
            declares_relations: properties.is_some_and(|p| p.contains_key("relations")),
            read_only_members: properties
                .and_then(|p| p.get("members"))
                .and_then(|m| m.get("readOnly"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }

    /// The typed relation keys under `allowed_links`: each `SemanticId[]`
    /// property whose name is one of its verbs.
    pub(crate) fn typed_keys<'a>(
        &'a self,
        allowed_links: &'a AllowedLinks,
    ) -> impl Iterator<Item = &'a str> + 'a {
        self.semantic_id_arrays
            .iter()
            .map(String::as_str)
            .filter(|key| allowed_links.contains_key(*key))
    }

    /// The typed shape rows lower into for the object type `vocabulary`
    /// describes; `None` when it has no typed relation key, so every row
    /// lowers into `relations`.
    pub(crate) fn shape(&self, vocabulary: &RelationVocabulary) -> Option<TypedShape> {
        let keys: Vec<String> = self
            .typed_keys(vocabulary.own_allowed_links()?)
            .map(str::to_string)
            .collect();
        (!keys.is_empty()).then_some(TypedShape {
            keys,
            declares_relations: self.declares_relations,
        })
    }
}

/// An array whose items are the semantic-core `SemanticId`.
fn is_semantic_id_array(property: &Value) -> bool {
    property.get("type").and_then(Value::as_str) == Some("array")
        && property
            .get("items")
            .and_then(|items| items.get("$ref"))
            .and_then(Value::as_str)
            .is_some_and(|r| {
                r.starts_with(super::embedded::SEMANTIC_CORE_BASE)
                    && r.ends_with("/SemanticId.json")
            })
}

/// The typed relation keys of the extracting object type, and whether its
/// schema also declares `relations`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypedShape {
    pub(crate) keys: Vec<String>,
    declares_relations: bool,
}

impl TypedShape {
    fn is_key(&self, verb: &str) -> bool {
        self.keys.iter().any(|k| k == verb)
    }
}

/// An embedded semantic-core `RelationDecl`. Field order is the canonical key
/// order; `composite` and `multiplicity` are always present (FR-104).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationDecl {
    pub verb: String,
    pub category: EdgeCategory,
    pub composite: bool,
    pub target: String,
    pub multiplicity: Multiplicity,
    /// The complete row facts supplied by the located carrier.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub located: Option<LocatedRelation>,
}

/// The additional required fields of a located relationship.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocatedRelation {
    pub name: String,
    pub source_multiplicity: Multiplicity,
    pub source_span: SourceLocus,
}

/// The `name` and `sourceSpan` of one `relations` element, at its index:
/// the embedded semantic-core carrier until `RelationDecl` holds them. On a
/// type whose schema declares no `relations`, one entry per row, which also
/// carries the row's `verb`, `target` and `multiplicity` cells as authored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelationSource {
    pub name: String,
    pub source_span: SourceLocus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiplicity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_path: Option<String>,
}

/// One extracted row: the declaration with its name, span, and the
/// `Target` and `Multiplicity` cells as authored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtractedRelation {
    pub(crate) name: String,
    pub(crate) decl: RelationDecl,
    pub(crate) source_span: SourceLocus,
    target_cell: String,
    multiplicity_cell: String,
    target_object: Option<String>,
    target_checked: bool,
}

/// The record-boundary shape of the extracted rows.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct RelationRecord {
    pub(crate) relations: Option<Vec<RelationDecl>>,
    pub(crate) sources: Option<Vec<RelationSource>>,
    /// Each typed relation key with its identities in row order.
    pub(crate) typed: BTreeMap<String, Vec<String>>,
}

impl ExtractedRelation {
    /// Project the same located rows into the keys the data schema owns.
    #[implements("FR-076-AC-25", "FR-081-AC-24")]
    pub(crate) fn project(
        rows: &[Self],
        typed: Option<&TypedShape>,
        ctx: &SemanticContext,
        record: &mut super::record::RecordOutcome,
    ) {
        let typed_key = |row: &Self| typed.is_some_and(|shape| shape.is_key(&row.decl.verb));
        if ctx
            .relation_schema
            .as_ref()
            .is_some_and(|schema| schema.declares_relations)
        {
            let generic = rows.iter().filter(|row| !typed_key(row));
            project_rows(record, "relations", generic, |row| {
                serde_json::to_value(&row.decl).expect("relationship declaration serializes")
            });
        }
        for key in typed.into_iter().flat_map(|shape| &shape.keys) {
            project_rows(
                record,
                key,
                rows.iter().filter(|row| row.decl.verb == *key),
                |row| Value::String(row.decl.target.clone()),
            );
        }
        if ctx.object_type_name() == Some("aggregate_root")
            && ctx
                .relation_schema
                .as_ref()
                .is_some_and(|schema| schema.read_only_members)
        {
            project_members(record, ctx, rows);
        }
    }

    fn source(&self) -> RelationSource {
        RelationSource {
            name: self.name.clone(),
            source_span: self.source_span.clone(),
            verb: None,
            target: None,
            multiplicity: None,
            validation_path: None,
        }
    }

    /// The record-boundary shape: parallel `relations` and
    /// `relationSources`, and under `typed` each typed key's identities.
    pub(crate) fn split(rows: Vec<Self>, typed: Option<&TypedShape>) -> RelationRecord {
        let Some(shape) = typed else {
            let sources = rows.iter().map(Self::source).collect();
            return RelationRecord {
                relations: Some(rows.into_iter().map(|row| row.decl).collect()),
                sources: Some(sources),
                typed: BTreeMap::new(),
            };
        };
        let mut record = RelationRecord {
            typed: shape.keys.iter().map(|k| (k.clone(), Vec::new())).collect(),
            ..RelationRecord::default()
        };
        let (keyed, untyped): (Vec<Self>, Vec<Self>) = rows
            .into_iter()
            .partition(|row| shape.is_key(&row.decl.verb));
        if shape.declares_relations {
            record.sources = Some(untyped.iter().map(Self::source).collect());
            record.relations = Some(untyped.into_iter().map(|row| row.decl).collect());
        } else {
            // Every row is typed here: an untyped verb is `verb-not-typed-key`.
            let sources: Vec<RelationSource> = keyed
                .iter()
                .map(|row| RelationSource {
                    verb: Some(row.decl.verb.clone()),
                    target: Some(row.target_cell.clone()),
                    multiplicity: Some(row.multiplicity_cell.clone()),
                    validation_path: None,
                    ..row.source()
                })
                .collect();
            record.sources = (!sources.is_empty()).then_some(sources);
        }
        for row in keyed {
            if let Some(identities) = record.typed.get_mut(&row.decl.verb) {
                identities.push(row.decl.target);
            }
        }
        record
    }
}

fn project_rows<'a>(
    record: &mut super::record::RecordOutcome,
    key: &str,
    rows: impl Iterator<Item = &'a ExtractedRelation>,
    value: impl Fn(&ExtractedRelation) -> Value,
) {
    let mut rows = rows.peekable();
    if let Some(first) = rows.peek() {
        record.sources.push(super::record::RecordSource {
            key: key.to_string(),
            source_span: first.source_span.clone(),
        });
    }
    record
        .record
        .insert(key.to_string(), Value::Array(rows.map(value).collect()));
    record
        .availability
        .insert(key.to_string(), KindAvailability::available(false));
}

#[implements("FR-081-AC-24")]
fn project_members(
    record: &mut super::record::RecordOutcome,
    ctx: &SemanticContext,
    rows: &[ExtractedRelation],
) {
    let rows = || rows.iter().filter(|row| row.decl.composite);
    let roles = ctx
        .construct_references
        .as_ref()
        .and_then(|refs| refs.roles("members"));
    let mut diagnostics = Vec::new();
    if let (Some(roles), Some(vocabulary)) = (roles, ctx.relation_vocabulary.as_ref()) {
        for row in rows().filter(|row| row.target_checked) {
            if row.target_object.as_deref().is_some_and(|object| {
                roles
                    .iter()
                    .any(|role| vocabulary.roles_of(object).contains(role))
            }) {
                continue;
            }
            let mut diagnostic = SemanticDiagnostic::new(
                "semantic.invalid-model-cell",
                SemanticSeverity::Error,
                row.source_span.start_line,
                format!(
                    "artifact {} declares relationships in Relationships: aggregate member {} must carry one of the roles {}",
                    ctx.path,
                    row.decl.target,
                    roles.join(", ")
                ),
            ).with_reason("aggregate-member-role");
            diagnostic.section = Some(SECTION.to_string());
            diagnostic.source_span = Some(row.source_span.clone());
            diagnostics.push(diagnostic);
        }
    }
    if !diagnostics.is_empty() {
        record
            .availability
            .insert("members".into(), entry_errors(&diagnostics));
        record.diagnostics.extend(diagnostics);
    } else if roles.is_some() && rows().any(|row| !row.target_checked) {
        record.availability.insert(
            "members".into(),
            KindAvailability::unavailable("no-bundle-index"),
        );
    } else {
        project_rows(record, "members", rows(), |row| {
            serde_json::to_value(&row.decl).expect("relationship declaration serializes")
        });
    }
}

/// What relationships extraction produced for one artifact.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct RelationsOutcome {
    /// Present exactly when `availability` is `available`.
    pub(crate) relations: Option<Vec<ExtractedRelation>>,
    /// The typed relation keys rows lower into; `None` lowers every row into
    /// `relations`.
    pub(crate) typed: Option<TypedShape>,
    /// Absent when the artifact neither names the token nor holds a
    /// relationship-shaped table.
    pub(crate) availability: Option<KindAvailability>,
    pub(crate) diagnostics: Vec<SemanticDiagnostic>,
    /// Indexed targets resolved by relationship rows, with both source loci.
    pub(crate) resolved_references: Vec<super::ResolvedReference>,
    pub(crate) occurrences: Vec<RowOccurrence>,
    pub(crate) incomplete_occurrences: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RowOccurrence {
    pub name: String,
    pub verb: String,
    pub target: String,
    pub span: SourceLocus,
    pub disposition: RowDisposition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowDisposition {
    Admitted,
    Dangling,
    TypeMismatch,
    Invalid,
}

#[implements("FR-103-AC-9")]
fn retain_rejected_table(
    out: &mut RelationsOutcome,
    ctx: &SemanticContext,
    lines: &[&str],
    table: &Table,
) {
    let column = |key| {
        table
            .headers
            .iter()
            .position(|heading| strip_ticks(heading) == key)
    };
    let Some(verb_column) = column("Verb") else {
        out.incomplete_occurrences |= !table.rows.is_empty();
        return;
    };
    let name_column = column("Name");
    let target_column = column("Target");
    for (line, cells) in &table.rows {
        let cell = |column: Option<usize>| {
            column
                .and_then(|index| cells.get(index))
                .map_or("", |text| strip_ticks(text))
        };
        let verb = cell(Some(verb_column));
        if verb.is_empty() {
            out.incomplete_occurrences = true;
            continue;
        }
        out.occurrences.push(RowOccurrence {
            name: cell(name_column).to_owned(),
            verb: verb.to_owned(),
            target: cell(target_column).to_owned(),
            span: line_span(ctx, lines, *line),
            disposition: RowDisposition::Invalid,
        });
    }
}

/// Every diagnostic FR-104 names; each variant fixes its code, severity, and
/// `reason`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Finding {
    /// A relationship table or block the manifest or grammar does not admit.
    NotExtractable,
    UnownedTable,
    SecondTable,
    SecondSection,
    NameNotIdentifier,
    DuplicateName,
    InverseVerb {
        forward: String,
    },
    Generalization,
    UnknownVerb,
    VerbNotAllowed,
    /// The schema declares no `relations` and the verb is no typed key.
    VerbNotTypedKey,
    TargetNotId(Unresolved),
    TargetNotAllowed {
        object: Option<String>,
    },
    TargetKindMismatch {
        object: Option<String>,
        target_span: Option<SourceLocus>,
    },
    Multiplicity {
        why: String,
    },
    SourceMultiplicity {
        why: String,
    },
    DeclaredInFrontmatter,
    /// A composite verb the `## Members` table of the object type derives
    /// (quoin FR-123).
    DeclaredInMembers,
    /// A typed relation key declared in frontmatter: a second declaration
    /// site beside the `## Relationships` rows.
    TypedKeyInFrontmatter {
        key: String,
    },
    /// A `## Relationships` section with no block (warning).
    NoBlock,
    /// The surface supplies no relation vocabulary (advisory).
    NoVocabulary,
    /// The surface supplies no bundle package to qualify targets under
    /// (advisory).
    NoBundlePackage,
    /// A row target lowered without a bundle index to check it (advisory).
    UnresolvedTarget,
}

impl Finding {
    fn code(&self) -> &'static str {
        match self {
            Self::NotExtractable => "semantic.feature-not-extractable",
            Self::UnownedTable => "semantic.record-invalid",
            Self::SecondTable | Self::SecondSection => "semantic.duplicate-section",
            Self::DuplicateName | Self::DeclaredInFrontmatter | Self::DeclaredInMembers => {
                "semantic.duplicate-model-entry"
            }
            Self::TypedKeyInFrontmatter { .. } => "semantic.duplicate-authority",
            Self::NameNotIdentifier
            | Self::InverseVerb { .. }
            | Self::Generalization
            | Self::UnknownVerb
            | Self::VerbNotAllowed
            | Self::VerbNotTypedKey
            | Self::TargetNotId(_)
            | Self::TargetNotAllowed { .. }
            | Self::Multiplicity { .. }
            | Self::SourceMultiplicity { .. } => "semantic.invalid-model-cell",
            Self::TargetKindMismatch { .. } => "semantic.reference-kind-mismatch",
            Self::NoBlock => "semantic.relationships-no-block",
            Self::NoVocabulary => "semantic.relationships-no-vocabulary",
            Self::NoBundlePackage => "semantic.relationships-no-bundle-package",
            Self::UnresolvedTarget => "semantic.unresolved-target",
        }
    }

    fn severity(&self) -> SemanticSeverity {
        match self {
            Self::NoBlock => SemanticSeverity::Warning,
            Self::NoVocabulary | Self::NoBundlePackage | Self::UnresolvedTarget => {
                SemanticSeverity::Advisory
            }
            Self::NotExtractable
            | Self::UnownedTable
            | Self::SecondTable
            | Self::SecondSection
            | Self::NameNotIdentifier
            | Self::DuplicateName
            | Self::InverseVerb { .. }
            | Self::Generalization
            | Self::UnknownVerb
            | Self::VerbNotAllowed
            | Self::VerbNotTypedKey
            | Self::TargetNotId(_)
            | Self::TargetNotAllowed { .. }
            | Self::TargetKindMismatch { .. }
            | Self::Multiplicity { .. }
            | Self::SourceMultiplicity { .. }
            | Self::DeclaredInFrontmatter
            | Self::DeclaredInMembers
            | Self::TypedKeyInFrontmatter { .. } => SemanticSeverity::Error,
        }
    }

    fn reason(&self) -> &'static str {
        match self {
            Self::NotExtractable => RELATIONSHIPS_TOKEN,
            Self::UnownedTable => "unowned-relationships-table",
            Self::SecondTable => "second-table",
            Self::SecondSection => "second-section",
            Self::NameNotIdentifier => "name-not-identifier",
            Self::DuplicateName => "duplicate-name",
            Self::InverseVerb { .. } => "inverse-verb",
            Self::Generalization => "generalization",
            Self::UnknownVerb => "unknown-verb",
            Self::VerbNotAllowed => "verb-not-allowed",
            Self::VerbNotTypedKey => "verb-not-typed-key",
            Self::TargetNotId(_) => "target-not-id",
            Self::TargetNotAllowed { .. } => "target-not-allowed",
            Self::TargetKindMismatch { .. } => "wrong-kind",
            Self::Multiplicity { .. } => "multiplicity",
            Self::SourceMultiplicity { .. } => "source-multiplicity",
            Self::DeclaredInFrontmatter => "declared-in-frontmatter",
            Self::DeclaredInMembers => "declared-in-members",
            Self::TypedKeyInFrontmatter { .. } => "frontmatter-key",
            Self::NoBlock => "no-block",
            Self::NoVocabulary => NO_VOCABULARY,
            Self::NoBundlePackage => NO_BUNDLE_PACKAGE,
            Self::UnresolvedTarget => "no-bundle-index",
        }
    }

    /// What is wrong, naming the offending cells of `row` when there is one.
    fn detail(&self, ctx: &SemanticContext, row: Option<&Row<'_>>) -> String {
        let (name, verb, target) = row.map_or(("", "", ""), |r| (r.name, r.verb, r.target));
        let object_type = ctx
            .relation_vocabulary
            .as_ref()
            .and_then(|v| v.object_type.as_deref())
            .unwrap_or("<none>");
        match self {
            Self::UnownedTable => format!(
                "unexpected `relations` for object type {object_type}: no relation projection or Relationships table locator is declared"
            ),
            Self::NotExtractable => {
                if ctx.module.mappings.iter().any(|m| m == RELATIONSHIPS_TOKEN) {
                    format!(
                        "relationships are declared only as one `{}` table under `## {SECTION}`",
                        COLUMNS.join(" | ")
                    )
                } else {
                    format!(
                        "the module {} manifest does not declare the `{RELATIONSHIPS_TOKEN}` mapping",
                        ctx.module.package
                    )
                }
            }
            Self::SecondTable => "a second table; one per artifact".to_string(),
            Self::SecondSection => "a second `## Relationships` section".to_string(),
            Self::NameNotIdentifier => format!("name {name:?} is not an Identifier"),
            Self::DuplicateName => format!("name {name} is declared twice"),
            Self::InverseVerb { forward } if forward == SPECIALIZES => format!(
                "`{verb}` is the inverse label of `{SPECIALIZES}`; {target} declares the specialization through the FR-075 `generalization` mapping (frontmatter `relationships` with `type: {SPECIALIZES}`)"
            ),
            Self::InverseVerb { forward } => format!(
                "`{verb}` is the inverse label of `{forward}`; declare `{forward}` on {target}, the artifact that declares the edge"
            ),
            Self::Generalization => format!(
                "`{SPECIALIZES}` is not a relationship row; declare the specialization through the FR-075 `generalization` mapping (frontmatter `relationships` with `type: {SPECIALIZES}`)"
            ),
            Self::UnknownVerb => format!("verb `{verb}` is not in the edge_types registry"),
            Self::VerbNotAllowed => {
                format!("verb `{verb}` is not in the allowed_links of object type {object_type}")
            }
            Self::VerbNotTypedKey => format!(
                "verb `{verb}` is no typed relation key of object type {object_type}, whose data schema declares no `relations`"
            ),
            Self::TargetNotId(_) => format!(
                "target {target:?} is not a bundle artifact id, an `ix://<org>/<repo>/<id>` identity of a bundle artifact, or an identity in an imported package"
            ),
            Self::TargetNotAllowed { object } => format!(
                "target {target} (object type {}) satisfies no allowed_links token of `{verb}` for object type {object_type}",
                object.as_deref().unwrap_or("<none>")
            ),
            Self::TargetKindMismatch { object, .. } => format!(
                "target {target} (object type {}) satisfies no allowed_links token of `{verb}` for object type {object_type}",
                object.as_deref().unwrap_or("<none>")
            ),
            Self::Multiplicity { why } => format!("row {name}: {why}"),
            Self::SourceMultiplicity { why } => format!("row {name}: {SOURCE_MULTIPLICITY}: {why}"),
            Self::DeclaredInFrontmatter => format!(
                "`{verb}` {target} is also declared in frontmatter `relationships`; declare it once"
            ),
            Self::DeclaredInMembers => format!(
                "`{verb}` is derived from the `## Members` table of object type {object_type}; declare the member there"
            ),
            Self::TypedKeyInFrontmatter { key } => format!(
                "frontmatter key `{key}` is a typed relation key of object type {object_type}; it is declared only by `## {SECTION}` rows"
            ),
            Self::NoBlock => format!(
                "the section holds no `{}` table; nothing is extracted",
                COLUMNS.join(" | ")
            ),
            Self::NoVocabulary => "this surface supplies no relation vocabulary (edge_types, roles, allowed_links); the rows are not checked or extracted".to_string(),
            Self::NoBundlePackage => "this surface supplies no bundle package (`<org>/<repo>`) to qualify targets under; the rows are not checked or extracted".to_string(),
            Self::UnresolvedTarget => format!(
                "target {target} is not checked against the bundle: this surface supplies no bundle index"
            ),
        }
    }

    fn diagnostic(
        &self,
        ctx: &SemanticContext,
        lines: &[&str],
        section: Section<'_>,
        line: usize,
        row: Option<&Row<'_>>,
    ) -> SemanticDiagnostic {
        let mut d = SemanticDiagnostic::new(
            self.code(),
            self.severity(),
            line,
            format!(
                "artifact {} declares {RELATIONSHIPS_TOKEN} in {} at line {line}: {}",
                ctx.path,
                section.display(),
                self.detail(ctx, row)
            ),
        )
        .with_reason(self.reason());
        d.source_span = Some(line_span(ctx, lines, line));
        if let Self::TargetKindMismatch {
            target_span: Some(target_span),
            ..
        } = self
        {
            d.target_span = Some(target_span.clone());
        }
        d.section = Some(section.label());
        d
    }
}

/// The `availability.relations` reason of a surface with no vocabulary.
const NO_VOCABULARY: &str = "no-relation-vocabulary";

/// The `availability.relations` reason of a surface with no bundle package.
const NO_BUNDLE_PACKAGE: &str = "no-bundle-package";

/// The `<org>/<repo>` targets qualify under: the bundle's package, else the
/// package of an explicit `ix://<org>/<repo>/…` source identity. Never the
/// module's package: that names the module, not the artifact's bundle.
pub(crate) fn bundle_package(ctx: &SemanticContext) -> Option<&str> {
    if !ctx.bundle.package.is_empty() {
        return Some(&ctx.bundle.package);
    }
    ctx.source_identity
        .as_deref()
        .and_then(IxRef::parse)
        .map(|identity| identity.package())
}

/// The stripped cells of one table row.
struct Row<'a> {
    line: usize,
    name: &'a str,
    verb: &'a str,
    target: &'a str,
    multiplicity: &'a str,
    source_multiplicity: &'a str,
}

impl<'a> Row<'a> {
    fn new(line: usize, cells: &'a [String], source_column: bool) -> Self {
        let cell = |i: usize| cells.get(i).map_or("", |c| strip_ticks(c));
        Self {
            line,
            name: cell(0),
            verb: cell(1),
            target: cell(2),
            multiplicity: cell(3),
            source_multiplicity: if source_column { cell(4) } else { "" },
        }
    }
}

/// The `(verb, identity)` of every frontmatter `relationships` entry: a bare
/// id under the bundle's package, an `ix://<org>/<repo>/…/<id>` path reduced
/// to `ix://<org>/<repo>/<id>` (FR-026), an absent `type` read as
/// `references`.
fn frontmatter_edges(
    frontmatter: Option<&serde_json::Map<String, Value>>,
    package: &str,
) -> Vec<(String, String)> {
    let Some(entries) = frontmatter
        .and_then(|fm| fm.get("relationships"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let target = entry.get("target").and_then(Value::as_str)?;
            let verb = entry
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("references");
            let identity = if target.starts_with("ix://") {
                let parsed = IxRef::parse(target)?;
                // The bundle package's spelling stands for its own package
                // under any ASCII case; an imported package stays verbatim.
                let owner = if parsed.package().eq_ignore_ascii_case(package) {
                    package
                } else {
                    parsed.package()
                };
                format!("ix://{owner}/{}", parsed.last_segment())
            } else {
                format!("ix://{package}/{target}")
            };
            Some((verb.to_string(), identity))
        })
        .collect()
}

/// A row that passed every check.
struct Lowered {
    relation: ExtractedRelation,
    /// Lowered without a bundle index to check its target.
    unchecked: bool,
    resolved_reference: Option<super::ResolvedReference>,
}

/// Row reader state: names seen, frontmatter edges.
struct RowCheck<'a> {
    ctx: &'a SemanticContext,
    vocabulary: &'a RelationVocabulary,
    package: &'a str,
    own: OwnArtifact<'a>,
    names: Vec<String>,
    frontmatter: Vec<(String, String)>,
    typed: Option<&'a TypedShape>,
}

impl RowCheck<'_> {
    /// FR-104 row checks in order; the first failure is the row's refusal.
    fn check(&mut self, row: &Row<'_>, lines: &[&str]) -> Result<Lowered, Finding> {
        let vocabulary = self.vocabulary;
        if !is_identifier(row.name) {
            return Err(Finding::NameNotIdentifier);
        }
        if self.names.iter().any(|n| n == row.name) {
            return Err(Finding::DuplicateName);
        }
        self.names.push(row.name.to_string());
        if let Some(forward) = vocabulary.forward_of_inverse(row.verb) {
            return Err(Finding::InverseVerb {
                forward: forward.to_string(),
            });
        }
        if row.verb == SPECIALIZES {
            return Err(Finding::Generalization);
        }
        let Some(entry) = vocabulary.edge_types.get(row.verb) else {
            return Err(Finding::UnknownVerb);
        };
        let Some(allowed) = vocabulary.allowed_targets(row.verb) else {
            return Err(Finding::VerbNotAllowed);
        };
        let located = located_relationships(self.ctx);
        if !located && entry.composite && self.ctx.declared_tables.declares(ModelFeature::Members) {
            return Err(Finding::DeclaredInMembers);
        }
        if !located
            && self
                .typed
                .is_some_and(|shape| !shape.declares_relations && !shape.is_key(row.verb))
        {
            return Err(Finding::VerbNotTypedKey);
        }
        let target = resolve_target(self.ctx, self.package, &self.own, row.target, is_id_segment)
            .map_err(Finding::TargetNotId)?;
        if let Target::Bundle { object, .. } = &target {
            if !allowed
                .iter()
                .any(|token| vocabulary.satisfies(token, *object))
            {
                return Err(Finding::TargetNotAllowed {
                    object: object.map(str::to_string),
                });
            }
        }
        if let Target::Imported {
            object,
            indexed: true,
            source_span,
            ..
        } = &target
        {
            if !allowed
                .iter()
                .any(|token| vocabulary.satisfies(token, *object))
            {
                return Err(Finding::TargetKindMismatch {
                    object: object.map(str::to_string),
                    target_span: source_span.clone(),
                });
            }
        }
        let multiplicity =
            parse_multiplicity(row.multiplicity, row.line, located).map_err(|why| {
                Finding::Multiplicity {
                    why: if located {
                        format!("Multiplicity: {why}")
                    } else {
                        why
                    },
                }
            })?;
        let source_multiplicity = if !located || row.source_multiplicity.is_empty() {
            Multiplicity::default()
        } else {
            parse_multiplicity(row.source_multiplicity, row.line, true)
                .map_err(|why| Finding::SourceMultiplicity { why })?
        };
        let identity = target.identity();
        if !located
            && self
                .frontmatter
                .iter()
                .any(|(verb, fm_target)| verb == row.verb && fm_target == identity)
        {
            return Err(Finding::DeclaredInFrontmatter);
        }
        let source_span = line_span(self.ctx, lines, row.line);
        let (target_object, target_checked) = match &target {
            Target::Bundle { object, .. } => (*object, true),
            Target::Imported {
                object, indexed, ..
            } => (*object, *indexed),
            Target::Unchecked { .. } => (None, false),
        };
        let resolved_reference = match &target {
            Target::Imported {
                indexed: true,
                source_span: Some(target_span),
                ..
            } => Some(super::ResolvedReference {
                identity: identity.to_string(),
                reference_span: source_span.clone(),
                target_span: target_span.clone(),
            }),
            _ => None,
        };
        Ok(Lowered {
            relation: ExtractedRelation {
                name: row.name.to_string(),
                decl: RelationDecl {
                    verb: row.verb.to_string(),
                    category: entry.category,
                    composite: entry.composite,
                    target: identity.to_string(),
                    multiplicity,
                    located: located.then(|| LocatedRelation {
                        name: row.name.to_string(),
                        source_multiplicity,
                        source_span: source_span.clone(),
                    }),
                },
                source_span,
                target_cell: row.target.to_string(),
                multiplicity_cell: row.multiplicity.to_string(),
                target_object: target_object.map(str::to_string),
                target_checked,
            },
            unchecked: matches!(target, Target::Unchecked { .. }),
            resolved_reference,
        })
    }
}

/// A required FR-070 multiplicity cell.
fn parse_multiplicity(cell: &str, line: usize, located: bool) -> Result<Multiplicity, String> {
    if cell.is_empty() {
        return Err("the Multiplicity cell is empty".to_string());
    }
    let mut found = Vec::new();
    let bound = map_multiplicity(cell, line, &mut found).ok_or_else(|| {
        found
            .into_iter()
            .next()
            .map_or_else(|| "malformed multiplicity".to_string(), |d| d.message)
    })?;
    if located
        && (i32::try_from(bound.lower).is_err()
            || bound.upper.is_some_and(|n| i32::try_from(n).is_err()))
    {
        return Err("bound exceeds the semantic-core int32 range".to_owned());
    }
    Ok(bound)
}

fn is_relationship_header(headers: &[String], located: bool) -> bool {
    headers
        .first()
        .is_some_and(|h| strip_ticks(h) == COLUMNS[0])
        && headers.iter().all(|h| {
            let cell = strip_ticks(h);
            COLUMNS.contains(&cell) || (located && cell == SOURCE_MULTIPLICITY)
        })
}

fn is_exact_header(table: &Table, located: bool) -> bool {
    (table.headers.len() == COLUMNS.len()
        || (located
            && table.headers.len() == COLUMNS.len() + 1
            && strip_ticks(&table.headers[COLUMNS.len()]) == SOURCE_MULTIPLICITY))
        && table
            .headers
            .iter()
            .zip(COLUMNS)
            .all(|(h, c)| strip_ticks(h) == c)
}

/// `unavailable` with `entry-errors` when any diagnostic is an error, else
/// `otherwise`.
fn settle(diagnostics: &[SemanticDiagnostic], otherwise: KindAvailability) -> KindAvailability {
    if diagnostics.iter().any(SemanticDiagnostic::is_error) {
        entry_errors(diagnostics)
    } else {
        otherwise
    }
}

/// FR-076 over one document.
#[implements("FR-076-CON-1", "FR-076-CON-2", "FR-076-AC-25", "FR-076-AC-26")]
#[implements("FR-076-AC-28")]
pub(crate) fn extract_relations(raw: &str, ctx: &SemanticContext) -> RelationsOutcome {
    let parsed = crate::parser::frontmatter::extract_frontmatter_ref(raw);
    read_relations(raw, ctx, parsed.frontmatter.as_ref(), parsed.body, false)
}

#[implements("FR-103-AC-9")]
pub(crate) fn extract_path_rows(
    raw: &str,
    ctx: &SemanticContext,
    frontmatter: &serde_json::Map<String, Value>,
    body: &str,
) -> RelationsOutcome {
    if !located_relationships(ctx) {
        return RelationsOutcome::default();
    }
    read_relations(raw, ctx, Some(frontmatter), body, true)
}

#[implements("FR-076-AC-30")]
fn read_relations(
    raw: &str,
    ctx: &SemanticContext,
    frontmatter: Option<&serde_json::Map<String, Value>>,
    body: &str,
    retain_occurrences: bool,
) -> RelationsOutcome {
    let lines = lines(raw);
    let body_start = raw[..raw.len().saturating_sub(body.len())]
        .split('\n')
        .count()
        .max(1);
    let headings = level2_headings(&lines);
    let declared = ctx.module.mappings.iter().any(|m| m == RELATIONSHIPS_TOKEN);
    let located = located_relationships(ctx);
    let mut out = RelationsOutcome::default();

    // FR-075 refusal rule: a relationship-shaped table anywhere the feature
    // is not declared; under the token, anywhere but `## Relationships`.
    let preamble_end = headings.first().map_or(lines.len() + 1, |h| h.1);
    let regions = std::iter::once((Section::Preamble, body_start, preamble_end)).chain(
        headings
            .iter()
            .filter(|(h, _, _)| !(declared && h == SECTION))
            .map(|(h, start, end)| (Section::Heading(h), start + 1, *end)),
    );
    for (region, from, to) in regions {
        for block in blocks_in(&lines, from, to) {
            if let Block::Table(table) = block {
                if is_relationship_header(&table.headers, located) {
                    if retain_occurrences {
                        retain_rejected_table(&mut out, ctx, &lines, &table);
                    }
                    out.diagnostics.push(
                        Finding::NotExtractable.diagnostic(ctx, &lines, region, table.line, None),
                    );
                }
            }
        }
    }
    if !declared {
        out.availability = (!out.diagnostics.is_empty()).then(|| entry_errors(&out.diagnostics));
        return out;
    }
    out.typed = ctx
        .relation_vocabulary
        .as_ref()
        .zip(ctx.relation_schema.as_ref())
        .and_then(|(vocabulary, schema)| schema.shape(vocabulary));
    if !located {
        if let (Some(shape), Some(frontmatter)) = (&out.typed, frontmatter) {
            for key in shape
                .keys
                .iter()
                .filter(|key| frontmatter.contains_key(key.as_str()))
            {
                out.diagnostics.push(
                    Finding::TypedKeyInFrontmatter { key: key.clone() }.diagnostic(
                        ctx,
                        &lines,
                        Section::Frontmatter,
                        1,
                        None,
                    ),
                );
            }
        }
    }

    let section = Section::Heading(SECTION);
    let mut sections = headings.iter().filter(|(h, _, _)| h == SECTION);
    let Some((_, heading, end)) = sections.next() else {
        out.availability = Some(settle(&out.diagnostics, KindAvailability::not_applicable()));
        return out;
    };
    for (_, line, end) in sections {
        if retain_occurrences {
            for block in blocks_in(&lines, *line + 1, *end) {
                match block {
                    Block::Table(table) => retain_rejected_table(&mut out, ctx, &lines, &table),
                    _ => out.incomplete_occurrences = true,
                }
            }
        }
        out.diagnostics
            .push(Finding::SecondSection.diagnostic(ctx, &lines, section, *line, None));
    }
    let blocks = blocks_in(&lines, heading + 1, *end);
    let outside = rows_outside(&lines, heading + 1, *end, &blocks);
    for &line in &outside {
        // The row is an occurrence no table carries.
        out.incomplete_occurrences |= retain_occurrences;
        out.diagnostics.push(row_outside_table(
            ctx,
            &lines,
            section,
            RELATIONSHIPS_TOKEN,
            line,
        ));
    }
    if blocks.is_empty() && outside.is_empty() {
        out.diagnostics
            .push(Finding::NoBlock.diagnostic(ctx, &lines, section, *heading, None));
        out.availability = Some(settle(&out.diagnostics, KindAvailability::not_applicable()));
        return out;
    }
    let mut read: Option<&Table> = None;
    let mut seen_table = false;
    for block in &blocks {
        let (refusal, line) = match block {
            Block::Table(table) if seen_table => (Finding::SecondTable, table.line),
            Block::Table(table) => {
                seen_table = true;
                if is_exact_header(table, located) {
                    read = Some(table);
                    continue;
                }
                (Finding::NotExtractable, table.line)
            }
            Block::Fence(fence) => (Finding::NotExtractable, fence.open_line),
            Block::List { line } => (Finding::NotExtractable, *line),
        };
        if retain_occurrences {
            match block {
                Block::Table(table) => retain_rejected_table(&mut out, ctx, &lines, table),
                _ => out.incomplete_occurrences = true,
            }
        }
        out.diagnostics
            .push(refusal.diagnostic(ctx, &lines, section, line, None));
    }
    let has_errors = out.diagnostics.iter().any(SemanticDiagnostic::is_error);
    let Some(table) = read else {
        out.availability = Some(entry_errors(&out.diagnostics));
        return out;
    };
    if located
        && !has_errors
        && ctx.relation_schema.is_some()
        && !owns_located_projection(ctx, "relations")
        && !owns_located_projection(ctx, "members")
        && out.typed.is_none()
        && !declares_relationship_table(ctx)
    {
        if retain_occurrences {
            retain_rejected_table(&mut out, ctx, &lines, table);
        }
        out.diagnostics
            .push(Finding::UnownedTable.diagnostic(ctx, &lines, section, table.line, None));
        out.availability = Some(entry_errors(&out.diagnostics));
        return out;
    }
    let Some(vocabulary) = ctx.relation_vocabulary.as_ref() else {
        if retain_occurrences {
            retain_rejected_table(&mut out, ctx, &lines, table);
        }
        // A shape error wins over the missing vocabulary (FR-104).
        out.availability = Some(if has_errors {
            entry_errors(&out.diagnostics)
        } else {
            out.diagnostics
                .push(Finding::NoVocabulary.diagnostic(ctx, &lines, section, *heading, None));
            KindAvailability::unavailable(NO_VOCABULARY)
        });
        return out;
    };
    let Some(package) = bundle_package(ctx) else {
        if retain_occurrences {
            retain_rejected_table(&mut out, ctx, &lines, table);
        }
        // As R1: a shape error wins over the missing package.
        out.availability = Some(if has_errors {
            entry_errors(&out.diagnostics)
        } else {
            out.diagnostics
                .push(Finding::NoBundlePackage.diagnostic(ctx, &lines, section, *heading, None));
            KindAvailability::unavailable(NO_BUNDLE_PACKAGE)
        });
        return out;
    };

    let own_str = |key: &str| frontmatter.and_then(|m| m.get(key)).and_then(Value::as_str);
    let mut check = RowCheck {
        ctx,
        vocabulary,
        package,
        own: OwnArtifact {
            id: own_str("id"),
            object: own_str("object"),
            // A relationship `Target` never admits `<id>/<member>` (FR-076):
            // this artifact's own operations are irrelevant here.
            operations: &[],
        },
        names: Vec::new(),
        frontmatter: frontmatter_edges(frontmatter, package),
        typed: out.typed.as_ref(),
    };
    let mut rows = Vec::new();
    // `no-bundle-index` advisories land only when no row errs (FR-104).
    let mut unresolved = Vec::new();
    for (line, cells) in &table.rows {
        let row = Row::new(*line, cells, located && table.headers.len() > COLUMNS.len());
        let checked = check.check(&row, &lines);
        if retain_occurrences {
            if row.verb.is_empty() {
                out.incomplete_occurrences = true;
            } else {
                let disposition = match &checked {
                    Ok(_) => RowDisposition::Admitted,
                    Err(Finding::TargetNotId(reason)) if *reason != Unresolved::Malformed => {
                        RowDisposition::Dangling
                    }
                    Err(Finding::TargetNotAllowed { .. } | Finding::TargetKindMismatch { .. }) => {
                        RowDisposition::TypeMismatch
                    }
                    Err(_) => RowDisposition::Invalid,
                };
                out.occurrences.push(RowOccurrence {
                    name: row.name.to_owned(),
                    verb: row.verb.to_owned(),
                    target: row.target.to_owned(),
                    span: line_span(ctx, &lines, row.line),
                    disposition,
                });
            }
        }
        match checked {
            Ok(lowered) => {
                if lowered.unchecked {
                    unresolved.push(Finding::UnresolvedTarget.diagnostic(
                        ctx,
                        &lines,
                        section,
                        row.line,
                        Some(&row),
                    ));
                }
                rows.push(lowered.relation);
                if let Some(reference) = lowered.resolved_reference {
                    out.resolved_references.push(reference);
                }
            }
            Err(refusal) => {
                out.diagnostics
                    .push(refusal.diagnostic(ctx, &lines, section, row.line, Some(&row)))
            }
        }
    }
    if out.diagnostics.iter().any(SemanticDiagnostic::is_error) {
        out.availability = Some(entry_errors(&out.diagnostics));
    } else {
        out.diagnostics.extend(unresolved);
        out.availability = Some(KindAvailability::available(false));
        out.relations = Some(rows);
    }
    out
}
