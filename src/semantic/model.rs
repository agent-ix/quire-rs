//! Model feature extraction (FR-075): identity, generalization, and abstract
//! types from frontmatter, and the model tables (populations and the
//! object-type sections), each gated by what the module manifest declares.
//!
//! Field features (`Presence`, `Subsets`, `Redefines`) are read by the
//! Properties extractor and operation frames by the Operations extractor;
//! this module owns their declaration shapes, the feature vocabulary, the
//! one refusal every extractor emits for an undeclared feature, and the
//! availability of the feature set as a whole.

use ix_trace_rs::implements;
use num_bigint::BigInt;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::clauses::{Expression, SourceLocus};
use super::context::SemanticContext;
use super::contract::SemanticSeverity;
use super::decl::{is_identifier, Multiplicity, TypeRef, TypeRefTarget};
use super::properties::{
    feature_columns, is_typed_prefix, map_multiplicity, map_type, strip_ticks, RowInput,
    PROPERTIES_SECTION,
};
use super::record::RecordSchema;
use super::relations::RelationVocabulary;
use super::scan::{blocks_in, level2_headings, lines, rows_outside, split_row_spans, Block, Table};
use super::systems::{
    self, AllocationRecord, ConnectionRecord, PartRecord, PortRecord, SystemsDecl,
};
use super::target::{resolve_reference, Admission, Declarations, OwnDeclaration, ReferenceRefusal};
use super::units::{resolve_token, Resolution, TokenKind, UnitToken};
use super::{AvailabilityState, KindAvailability, ResolvedReference, SemanticDiagnostic};
use crate::extract::assert_eval::headers_conform;
use crate::extract::dsl::ExtractionDsl;
use crate::extract::locator::{Locator, LocatorPrimitive};
use crate::parser::outside_rows::OUTSIDE_TABLE;

/// Every model feature FR-075 extracts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelFeature {
    Generalization,
    AbstractTypes,
    Presence,
    Subsetting,
    Redefinition,
    EffectFrames,
    FieldLinks,
    Population,
    Values,
    States,
    Transitions,
    Steps,
    Members,
    Vocabulary,
    Part,
    Port,
    Connection,
    Allocation,
    Features,
    Dimension,
    Terms,
    Unit,
    Stages,
    StageCapabilityBindings,
    StageOutcomes,
}

impl ModelFeature {
    /// The feature name used as a diagnostic `reason`; for a mapping
    /// feature it is also the `semantic.mappings` token that declares it.
    #[implements("FR-075-AC-31")]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Generalization => "generalization",
            Self::AbstractTypes => "abstract-types",
            Self::Presence => "presence",
            Self::Subsetting => "subsetting",
            Self::Redefinition => "redefinition",
            Self::EffectFrames => "effect-frames",
            Self::FieldLinks => super::field_links::FIELD_LINKS_TOKEN,
            Self::Population => "population",
            Self::Values => "values",
            Self::States => "states",
            Self::Transitions => "transitions",
            Self::Steps => "steps",
            Self::Members => "members",
            Self::Vocabulary => "vocabulary",
            Self::Part => "part",
            Self::Port => "port",
            Self::Connection => "connection",
            Self::Allocation => "allocation",
            Self::Features => "features",
            Self::Dimension => "dimension",
            Self::Terms => "terms",
            Self::Unit => "unit",
            Self::Stages => "stages",
            Self::StageCapabilityBindings => "stage_capability_bindings",
            Self::StageOutcomes => "stage_outcomes",
        }
    }

    /// Is this mapping feature named by the module's `semantic.mappings`?
    /// A table feature is declared by a locator instead, never by a token.
    #[implements("FR-075-AC-31")]
    pub(crate) fn declared_by_mappings(self, ctx: &SemanticContext) -> bool {
        let is_mapping = match self {
            Self::Generalization
            | Self::AbstractTypes
            | Self::Presence
            | Self::Subsetting
            | Self::Redefinition
            | Self::EffectFrames
            | Self::FieldLinks => true,
            Self::Population
            | Self::Values
            | Self::States
            | Self::Transitions
            | Self::Steps
            | Self::Members
            | Self::Vocabulary
            | Self::Part
            | Self::Port
            | Self::Connection
            | Self::Allocation
            | Self::Features
            | Self::Dimension
            | Self::Terms
            | Self::Unit
            | Self::Stages
            | Self::StageCapabilityBindings
            | Self::StageOutcomes => false,
        };
        is_mapping && ctx.module.mappings.iter().any(|m| m == self.name())
    }
    /// Is this one of the systems-model tables, of which an artifact
    /// declares at most one?
    #[implements("FR-075-AC-31")]
    pub(crate) fn is_systems(self) -> bool {
        match self {
            Self::Part | Self::Port | Self::Connection | Self::Allocation => true,
            Self::Generalization
            | Self::AbstractTypes
            | Self::Presence
            | Self::Subsetting
            | Self::Redefinition
            | Self::EffectFrames
            | Self::FieldLinks
            | Self::Population
            | Self::Values
            | Self::States
            | Self::Transitions
            | Self::Steps
            | Self::Members
            | Self::Vocabulary
            | Self::Features
            | Self::Dimension
            | Self::Terms
            | Self::Unit
            | Self::Stages
            | Self::StageCapabilityBindings
            | Self::StageOutcomes => false,
        }
    }
}

/// One model table the engine can read: the columns it reads and how.
struct TableSpec {
    feature: ModelFeature,
    /// Every column the reader reads, in order; the first is the row key.
    columns: &'static [&'static str],
    /// Columns a declaring locator may not mark optional.
    required: &'static [&'static str],
    /// The reader; `None` for a table the engine recognises only to refuse.
    read: Option<fn(&mut TableRead<'_>)>,
}

/// The single source of truth for the model tables (FR-075 Outputs).
const TABLE_SPECS: [TableSpec; 18] = [
    TableSpec {
        feature: ModelFeature::Population,
        columns: &["Type"],
        required: &["Type"],
        read: Some(read_population),
    },
    TableSpec {
        feature: ModelFeature::Values,
        columns: &["Value", "Description"],
        required: &["Value"],
        read: Some(read_values),
    },
    TableSpec {
        feature: ModelFeature::States,
        columns: &["State", "Description"],
        required: &["State"],
        read: Some(read_states),
    },
    TableSpec {
        feature: ModelFeature::Transitions,
        columns: &["From", "To", "Trigger", "Guard", "Emits"],
        required: &["From", "To", "Trigger"],
        read: Some(read_transitions),
    },
    TableSpec {
        feature: ModelFeature::Steps,
        columns: &["Step", "Kind", "Consumes", "Emits", "Description"],
        required: &["Step", "Kind"],
        read: Some(read_steps),
    },
    TableSpec {
        feature: ModelFeature::Members,
        columns: &["Member", "Multiplicity"],
        required: &["Member", "Multiplicity"],
        read: Some(read_members),
    },
    TableSpec {
        feature: ModelFeature::Vocabulary,
        columns: &["Term", "Description"],
        required: &["Term"],
        read: Some(read_vocabulary),
    },
    TableSpec {
        feature: ModelFeature::Part,
        columns: &["Owner", "Declared Type", "Multiplicity"],
        required: &["Owner", "Declared Type", "Multiplicity"],
        read: Some(systems::read_part),
    },
    TableSpec {
        feature: ModelFeature::Port,
        columns: &["Owner", "Direction", "Interface", "Multiplicity"],
        required: &["Owner", "Direction", "Interface", "Multiplicity"],
        read: Some(systems::read_port),
    },
    TableSpec {
        feature: ModelFeature::Connection,
        columns: &[
            "Source",
            "Source Multiplicity",
            "Target",
            "Target Multiplicity",
            "Direction",
        ],
        required: &["Source", "Target", "Direction"],
        read: Some(systems::read_connection),
    },
    TableSpec {
        feature: ModelFeature::Allocation,
        columns: &["Source", "Target"],
        required: &["Source", "Target"],
        read: Some(systems::read_allocation),
    },
    TableSpec {
        feature: ModelFeature::Features,
        columns: &["Feature", "Kind"],
        required: &["Feature", "Kind"],
        read: Some(read_features),
    },
    TableSpec {
        feature: ModelFeature::Dimension,
        columns: &["Base"],
        required: &["Base"],
        read: Some(read_dimension),
    },
    TableSpec {
        feature: ModelFeature::Terms,
        columns: &["Dimension", "Exponent"],
        required: &["Dimension", "Exponent"],
        read: Some(read_terms),
    },
    TableSpec {
        feature: ModelFeature::Unit,
        columns: &["Dimension", "Target", "Scale", "Offset"],
        required: &["Dimension", "Scale", "Offset"],
        read: Some(read_unit),
    },
    TableSpec {
        feature: ModelFeature::Stages,
        columns: &["Stage ID", "Order", "Name", "Value"],
        required: &["Stage ID", "Order", "Name", "Value"],
        read: Some(read_stages),
    },
    TableSpec {
        feature: ModelFeature::StageCapabilityBindings,
        columns: &["Stage ID", "Capability", "Process"],
        required: &["Stage ID", "Capability", "Process"],
        read: Some(read_stage_capability_bindings),
    },
    TableSpec {
        feature: ModelFeature::StageOutcomes,
        columns: &["Stage ID", "Outcome ID", "Name", "Description"],
        required: &["Stage ID", "Outcome ID", "Name", "Description"],
        read: Some(read_stage_outcomes),
    },
];

impl TableSpec {
    /// Whether a column list fits this table: its first column is the
    /// table's key and every column is one the table reads.
    fn reads<C: AsRef<str>>(&self, columns: &[C]) -> bool {
        columns
            .first()
            .is_some_and(|first| strip_ticks(first.as_ref()) == self.columns[0])
            && columns
                .iter()
                .all(|c| self.columns.contains(&strip_ticks(c.as_ref())))
    }

    /// The table an undeclared table's header looks like, for refusing it:
    /// where tables share a key (`Source` names allocation and connection),
    /// the one with the fewest columns that reads the header.
    fn for_columns<C: AsRef<str>>(columns: &[C]) -> Option<&'static TableSpec> {
        TABLE_SPECS
            .iter()
            .filter(|spec| spec.reads(columns))
            .min_by_key(|spec| spec.columns.len())
            .or_else(|| {
                is_legacy_population_header(columns)
                    .then(|| Self::of(ModelFeature::Population))
                    .flatten()
            })
    }

    /// The table a `body_extraction` match key names.
    fn named(key: &str) -> Option<&'static TableSpec> {
        TABLE_SPECS.iter().find(|spec| spec.feature.name() == key)
    }

    fn of(feature: ModelFeature) -> Option<&'static TableSpec> {
        TABLE_SPECS.iter().find(|spec| spec.feature == feature)
    }
}

/// The retired per-member `Type | Extent` population header. It is no longer
/// a population table; it is recognised only to be refused (FR-075 Behavior).
fn is_legacy_population_header<C: AsRef<str>>(columns: &[C]) -> bool {
    let names: Vec<&str> = columns.iter().map(|c| strip_ticks(c.as_ref())).collect();
    names.first() == Some(&"Type")
        && names.contains(&"Extent")
        && names.iter().all(|n| matches!(*n, "Type" | "Extent"))
}

/// Refuse a table no declared locator owns. The retired `Type | Extent`
/// population header gets a message naming the current shape.
fn refuse_table(
    out: &mut ModelOutcome,
    ctx: &SemanticContext,
    lines: &[&str],
    table: &Table,
    feature: ModelFeature,
    section: Section<'_>,
) {
    out.declared = true;
    if is_legacy_population_header(&table.headers) {
        let mut d = not_extractable(ctx, lines, ModelFeature::Population, section, table.line);
        d.message = format!(
            "artifact {} declares a `Type | Extent` population table at line {}; a population lists member types in a `Type` table and declares one frontmatter `extent: closed|open`",
            ctx.path, table.line
        );
        out.diagnostics.push(d);
    } else {
        out.diagnostics
            .push(not_extractable(ctx, lines, feature, section, table.line));
    }
}

/// One `table_row` locator of the object type's `body_extraction` that
/// declares a model table (FR-075 Inputs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeclaredTable {
    section: String,
    columns: Vec<String>,
    optional: Vec<String>,
    feature: ModelFeature,
}

impl DeclaredTable {
    fn conforms(&self, table: &Table) -> bool {
        let headers: Vec<&str> = table.headers.iter().map(|h| strip_ticks(h)).collect();
        headers_conform(&headers, &self.columns, &self.optional)
    }
}

/// Every model table the object type declares.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct DeclaredTables(Vec<DeclaredTable>);

/// Sections whose contents the object type extracts as raw `section_body`
/// text. These may contain prose or lists alongside a separately declared
/// structured model table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct DeclaredSections(Vec<String>);

impl DeclaredSections {
    pub(crate) fn from_dsl(dsl: &ExtractionDsl) -> Self {
        let locators = dsl
            .yield_pattern
            .r#match
            .iter()
            .chain(dsl.yield_pattern.per_match.iter())
            .flat_map(|map| map.values())
            .flat_map(|locator| match locator {
                Locator::Primitive(primitive) => std::slice::from_ref(primitive),
                Locator::Fallback(chain) => chain.as_slice(),
            });
        let mut sections = Vec::new();
        for locator in locators {
            if let LocatorPrimitive::SectionBody { after_heading, .. } = locator {
                if !sections.iter().any(|heading| heading == after_heading) {
                    sections.push(after_heading.clone());
                }
            }
        }
        Self(sections)
    }

    fn contains(&self, heading: &str) -> bool {
        self.0.iter().any(|declared| declared == heading)
    }
}

impl DeclaredTables {
    /// Read the `table_row` locators of a typed extraction DSL. A locator
    /// declares a model table when its match key names the table, its
    /// `under_section` is set, and its `assert.columns` name the table's key
    /// first, only columns that table reads, and none of its required
    /// columns in `optional_columns`.
    #[implements("FR-081-AC-22")]
    pub(crate) fn from_dsl(
        dsl: &ExtractionDsl,
        record_schema: Option<&RecordSchema>,
        relation_vocabulary: Option<&RelationVocabulary>,
    ) -> Self {
        let locators = dsl
            .yield_pattern
            .r#match
            .iter()
            .chain(dsl.yield_pattern.per_match.iter())
            .flat_map(|map| map.iter())
            .filter_map(|(key, locator)| Some((TableSpec::named(key)?, locator)))
            .flat_map(|(spec, locator)| {
                let chain = match locator {
                    Locator::Primitive(p) => std::slice::from_ref(p),
                    Locator::Fallback(chain) => chain.as_slice(),
                };
                chain.iter().map(move |p| (spec, p))
            });
        let mut out = Vec::new();
        for (spec, primitive) in locators {
            let LocatorPrimitive::TableRow {
                under_section: Some(section),
                assert: Some(assert),
                ..
            } = primitive
            else {
                continue;
            };
            let Some(columns) = &assert.columns else {
                continue;
            };
            let optional = assert.optional_columns.clone().unwrap_or_default();
            let base_columns: Vec<&String> = columns
                .iter()
                .filter(|column| spec.columns.contains(&strip_ticks(column)))
                .collect();
            let relation_columns: Vec<&String> = columns
                .iter()
                .filter(|column| !spec.columns.contains(&strip_ticks(column)))
                .collect();
            let extended = !relation_columns.is_empty()
                && base_columns.len() + relation_columns.len() == columns.len()
                && spec.reads(&base_columns)
                && relation_columns.iter().all(|column| {
                    record_schema.is_some_and(|schema| {
                        schema.is_row_relation_field(
                            spec.feature.name(),
                            column,
                            relation_vocabulary,
                        )
                    })
                });
            if !spec.reads(columns) && !extended {
                continue;
            }
            if spec
                .required
                .iter()
                .any(|r| optional.iter().any(|o| o == r))
            {
                continue;
            }
            out.push(DeclaredTable {
                section: section.clone(),
                columns: columns.clone(),
                optional,
                feature: spec.feature,
            });
        }
        Self(out)
    }

    pub(crate) fn declares(&self, feature: ModelFeature) -> bool {
        self.0.iter().any(|t| t.feature == feature)
    }

    /// The `##` heading of the table the model key `key` is read under.
    pub(crate) fn section_of(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|t| t.feature.name() == key)
            .map(|t| t.section.as_str())
    }

    fn for_section<'a>(&'a self, heading: &'a str) -> impl Iterator<Item = &'a DeclaredTable> {
        self.0.iter().filter(move |t| t.section == heading)
    }
}

/// Where a model feature is declared.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Section<'a> {
    Frontmatter,
    /// Before the first `##` heading.
    Preamble,
    /// A `##` heading.
    Heading(&'a str),
    /// An operation under `## Operations`.
    Operation(&'a str),
}

impl Section<'_> {
    /// The structured `section` value of a refusal.
    pub(crate) fn label(self) -> String {
        match self {
            Self::Frontmatter => "frontmatter".to_string(),
            Self::Preamble => "preamble".to_string(),
            Self::Heading(h) => h.to_string(),
            Self::Operation(op) => format!("Operations / {op}"),
        }
    }

    /// The section as a refusal message names it.
    pub(crate) fn display(self) -> String {
        match self {
            Self::Frontmatter => "frontmatter".to_string(),
            Self::Preamble => "the preamble before the first `##` heading".to_string(),
            Self::Heading(h) => format!("`## {h}`"),
            Self::Operation(op) => format!("`## Operations` / `### {op}`"),
        }
    }
}

/// `semantic.row-outside-table`: the row at `line` of `section` is in no table
/// (FR-010), so nothing reads it.
pub(crate) fn row_outside_table(
    ctx: &SemanticContext,
    lines: &[&str],
    section: Section<'_>,
    reason: &str,
    line: usize,
) -> SemanticDiagnostic {
    let text = lines.get(line - 1).map_or("", |text| text.trim());
    let mut d = err(
        "semantic.row-outside-table",
        line,
        format!(
            "artifact {} has a line in {} at line {line} {OUTSIDE_TABLE}: '{text}'",
            ctx.path,
            section.display(),
        ),
    )
    .with_reason(reason);
    d.source_span = Some(line_span(ctx, lines, line));
    d.section = Some(section.label());
    d
}

/// `semantic.feature-not-extractable` (FR-075 Behavior): the artifact
/// declares `feature` in `section` at `line`, and its manifest does not.
pub(crate) fn not_extractable(
    ctx: &SemanticContext,
    lines: &[&str],
    feature: ModelFeature,
    section: Section<'_>,
    line: usize,
) -> SemanticDiagnostic {
    let mut d = SemanticDiagnostic::new(
        "semantic.feature-not-extractable",
        SemanticSeverity::Error,
        line,
        format!(
            "artifact {} declares {} in {} at line {line}; the module {} manifest does not declare it",
            ctx.path,
            feature.name(),
            section.display(),
            ctx.module.package
        ),
    )
    .with_reason(feature.name());
    d.source_span = Some(line_span(ctx, lines, line));
    d.section = Some(section.label());
    d
}

fn err(code: &str, line: usize, message: impl Into<String>) -> SemanticDiagnostic {
    SemanticDiagnostic::new(code, SemanticSeverity::Error, line, message)
}

/// `startLine`..`endLine` of one declaring line (FR-075 Outputs).
pub(crate) fn line_span(ctx: &SemanticContext, lines: &[&str], line: usize) -> SourceLocus {
    let (identity, _) = ctx.resolved_source_identity();
    let len = line
        .checked_sub(1)
        .and_then(|i| lines.get(i))
        .map(|l| l.trim_end_matches('\r').len())
        .unwrap_or(0);
    SourceLocus {
        source_identity: identity,
        path: ctx.path.clone(),
        start_line: line,
        start_column: 1,
        end_line: Some(line),
        end_column: Some(len + 1),
    }
}

/// The span of bytes `columns` (0-based, end exclusive) of `line`: an
/// inline expression's source bytes (FR-071 "Inline expressions").
pub(crate) fn text_span(
    ctx: &SemanticContext,
    line: usize,
    columns: std::ops::Range<usize>,
) -> SourceLocus {
    let (identity, _) = ctx.resolved_source_identity();
    SourceLocus {
        source_identity: identity,
        path: ctx.path.clone(),
        start_line: line,
        start_column: columns.start + 1,
        end_line: Some(line),
        end_column: Some(columns.end + 1),
    }
}

/// Authored presence of a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Presence {
    Required,
    Optional,
}

/// The artifact `id` (the declaration's identity) or its `title` (the
/// declared class name), at its frontmatter line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityDecl {
    pub value: String,
    pub source_span: SourceLocus,
}

/// A frontmatter `specializes` relationship.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupertypeDecl {
    pub target: String,
    pub source_span: SourceLocus,
}

/// Frontmatter `abstract: <bool>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AbstractDecl {
    pub value: bool,
    pub source_span: SourceLocus,
}

/// The `Presence`/`Subsets`/`Redefines` cells and the link cells of one
/// Properties row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldFeatureDecl {
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presence: Option<Presence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subsets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redefines: Option<String>,
    /// What the field links to, in column order (FR-075 CR-002).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<FieldLinkDecl>>,
    pub source_span: SourceLocus,
}

/// The artifacts one field links to by one verb (FR-075 CR-002).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldLinkDecl {
    pub verb: String,
    /// `SemanticId`s, in cell order.
    pub targets: Vec<String>,
}

/// The contract and frame lines of one operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationFrameDecl {
    pub operation: String,
    pub pre: Vec<String>,
    pub post: Vec<String>,
    pub modifies: Vec<String>,
    pub creates: Vec<String>,
    pub deletes: Vec<String>,
    pub source_span: SourceLocus,
}

/// One `Type` row of a population.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PopulationMemberDecl {
    #[serde(rename = "type")]
    pub type_ref: TypeRef,
    pub source_span: SourceLocus,
}

/// Whether a population holds exactly its declared instances (`closed`) or
/// may hold others (`open`); one per population (QSpec FR-153).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PopulationExtent {
    Closed,
    Open,
}

impl PopulationExtent {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "closed" => Some(Self::Closed),
            "open" => Some(Self::Open),
            _ => None,
        }
    }
}

/// A population's member types and its single extent (frontmatter
/// `extent: closed|open`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PopulationDecl {
    pub extent: PopulationExtent,
    pub extent_span: SourceLocus,
    pub members: Vec<PopulationMemberDecl>,
}

/// A `Value` or `State` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnumValueDecl {
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    pub source_span: SourceLocus,
}

/// A `From | To | Trigger | Guard | Emits` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionDecl {
    pub from: String,
    pub to: String,
    pub trigger: String,
    /// A `Guard` cell that is one `Identifier`: an invariant clause id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guard: Option<String>,
    /// Any other non-empty `Guard` cell, carried opaquely (FR-071 "Inline
    /// expressions").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guard_expression: Option<Expression>,
    /// The `SemanticId` of the declaration the `Emits` cell names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emits: Option<String>,
    pub source_span: SourceLocus,
}

/// The closed set of process step kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    Command,
    Event,
    Decision,
    Compensation,
    Wait,
}

/// A `Kind` cell that names no [`StepKind`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("step kind {0:?} is not command, event, decision, compensation, or wait")]
pub struct UnknownStepKind(pub String);

impl std::str::FromStr for StepKind {
    type Err = UnknownStepKind;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "command" => Ok(Self::Command),
            "event" => Ok(Self::Event),
            "decision" => Ok(Self::Decision),
            "compensation" => Ok(Self::Compensation),
            "wait" => Ok(Self::Wait),
            other => Err(UnknownStepKind(other.to_string())),
        }
    }
}

/// A `Step | Kind | Consumes | Emits | Description` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepDecl {
    pub name: String,
    pub kind: StepKind,
    /// The `SemanticId`s the `Consumes` cell names, in cell order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consumes: Option<Vec<String>>,
    /// The `SemanticId`s the `Emits` cell names, in cell order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emits: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    pub source_span: SourceLocus,
}

/// A `Member | Multiplicity` row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberDecl {
    pub target: String,
    pub multiplicity: Multiplicity,
    pub source_span: SourceLocus,
}

/// What a `Features` row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeatureKind {
    /// A declared field (FR-070 `fields`).
    Field,
    /// A declared operation (FR-071 `operations`).
    Operation,
}

/// A `Kind` cell of a `Features` row that names no [`FeatureKind`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("feature kind {0:?} is not field or operation")]
pub struct UnknownFeatureKind(pub String);

impl std::str::FromStr for FeatureKind {
    type Err = UnknownFeatureKind;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        [Self::Field, Self::Operation]
            .into_iter()
            .find(|kind| kind.as_str() == s)
            .ok_or_else(|| UnknownFeatureKind(s.to_string()))
    }
}

impl FeatureKind {
    /// The `Kind` cell spelling, which is also the serialized form.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Field => "field",
            Self::Operation => "operation",
        }
    }

    /// The other kind.
    pub fn other(self) -> Self {
        match self {
            Self::Field => Self::Operation,
            Self::Operation => Self::Field,
        }
    }
}

impl std::fmt::Display for FeatureKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A `Feature | Kind` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureOrderDecl {
    /// The `Feature` cell: the field or operation name.
    pub name: String,
    /// The `Kind` cell.
    pub kind: FeatureKind,
    /// The span of the row.
    pub source_span: SourceLocus,
}

/// A `Term | Description` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TermDecl {
    pub term: String,
    /// The `Description` cell; absent when empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<String>,
    pub source_span: SourceLocus,
}

/// The `Base` declaration of a physical dimension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionDecl {
    pub base: bool,
    pub source_span: SourceLocus,
}

/// A dimension and its integer exponent in a unit's dimension vector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionTermDecl {
    pub dimension: TypeRef,
    pub exponent: serde_json::Number,
    pub source_span: SourceLocus,
}

/// A unit's dimension, optional reference unit, and canonical scale/offset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitDecl {
    pub dimension: TypeRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<TypeRef>,
    pub scale: String,
    pub offset: String,
    pub source_span: SourceLocus,
}

/// One authored enterprise value-stream stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueStageDecl {
    pub id: String,
    pub name: String,
    pub order: u64,
    pub value: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outcomes: Vec<ValueStageOutcomeDecl>,
    pub source_span: SourceLocus,
}

/// One outcome authored under a value-stream stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueStageOutcomeDecl {
    pub id: String,
    pub name: String,
    pub doc: String,
    pub source_span: SourceLocus,
}

/// One binding from a local stage to indexed capability and process declarations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageCapabilityBindingDecl {
    pub stage_id: String,
    pub capability: String,
    pub process: String,
    pub source_span: SourceLocus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingStageOutcome {
    stage_id: String,
    outcome: ValueStageOutcomeDecl,
}

/// The FR-075 `model` record: every member is absent unless declared.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDeclarations {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity: Option<IdentityDecl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<IdentityDecl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supertypes: Option<Vec<SupertypeDecl>>,
    #[serde(rename = "abstract", skip_serializing_if = "Option::is_none")]
    pub abstract_type: Option<AbstractDecl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_features: Option<Vec<FieldFeatureDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_frames: Option<Vec<OperationFrameDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub population: Option<PopulationDecl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<EnumValueDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub states: Option<Vec<EnumValueDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transitions: Option<Vec<TransitionDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<StepDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<MemberDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vocabulary: Option<Vec<TermDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<SystemsDecl<PartRecord>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<SystemsDecl<PortRecord>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection: Option<SystemsDecl<ConnectionRecord>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allocation: Option<SystemsDecl<AllocationRecord>>,
    /// The `Features` table: the artifact's fields and operations as one
    /// sequence, in row order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature_order: Option<Vec<FeatureOrderDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stages: Option<Vec<ValueStageDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage_capability_bindings: Option<Vec<StageCapabilityBindingDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimension: Option<DimensionDecl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terms: Option<Vec<DimensionTermDecl>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<UnitDecl>,
}

/// What the frontmatter and table extraction of one artifact produced.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ModelOutcome {
    /// Identity, frontmatter, and table declarations.
    pub(crate) model: ModelDeclarations,
    /// Whether the artifact declared any frontmatter or table feature.
    pub(crate) declared: bool,
    /// The artifact's frontmatter `object`, for reference kind checks.
    pub(crate) object: Option<String>,
    /// The header line of the `Features` table read into `feature_order`.
    pub(crate) features_line: Option<usize>,
    /// The frontmatter `extent` and its line, read by the population table.
    pub(crate) population_extent: Option<(PopulationExtent, usize)>,
    /// Whether frontmatter carried an `extent` key, valid or not.
    extent_declared: bool,
    pub(crate) lossy: bool,
    /// Why a declaration reference could not be resolved at all
    /// (`no-bundle-index`, `no-bundle-package`): the model is unavailable
    /// with no error.
    pub(crate) unresolved: Option<&'static str>,
    pub(crate) diagnostics: Vec<SemanticDiagnostic>,
    /// Diagnostic indexes for cross-kind Dimension/Unit duplicates, which
    /// report the later declaration while preserving the earlier model.
    preserved_physical_conflicts: Vec<usize>,
    pub(crate) resolved_references: Vec<ResolvedReference>,
    pending_stage_outcomes: Vec<PendingStageOutcome>,
}

/// Names transitions and the `Features` table are checked against; `None`
/// skips the check because the referenced kind is already `unavailable`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ModelRefs<'a> {
    pub(crate) clause_ids: Option<&'a [String]>,
    pub(crate) operation_names: Option<&'a [String]>,
    pub(crate) field_names: Option<&'a [String]>,
}

/// FR-075 identity, frontmatter, and table features of one document.
pub(crate) fn extract_model(raw: &str, ctx: &SemanticContext, refs: ModelRefs<'_>) -> ModelOutcome {
    let lines = lines(raw);
    let mut out = ModelOutcome::default();
    let body_start = frontmatter_features(raw, &lines, ctx, &mut out);
    // Fed from `declared_operation_names`, not `refs.operation_names`: a
    // self-reference allocation `Source: <own-id>/<member>` must check
    // `<member>` against this document's own `## Operations` headings even
    // when a *different* operation's body has an error and makes
    // `refs.operation_names` (from `extract_operations`, gated on the whole
    // section parsing clean) `None`.
    let own_operations = super::clauses::declared_operation_names(raw);
    let scope = ReferenceScope::new(raw, ctx);
    table_features(
        &lines,
        body_start,
        ctx,
        refs,
        &own_operations,
        &scope,
        &mut out,
    );
    out
}

/// Whether `table` is a typed field table with a link column (CR-002).
fn has_link_column(table: &Table, ctx: &SemanticContext) -> bool {
    is_typed_prefix(&table.headers)
        && feature_columns(&table.headers, ctx).is_ok_and(|columns| {
            columns
                .iter()
                .any(|column| column.feature() == ModelFeature::FieldLinks)
        })
}

/// What FR-075 declaration references resolve against: the extracted
/// artifact's own declaration, the bundle's state, and its declarations,
/// built on the first reference cell read.
pub(super) struct ReferenceScope {
    own: OwnDeclaration,
    state: ScopeState,
    declarations: std::cell::OnceCell<Declarations>,
}

/// Whether reference items can be resolved.
enum ScopeState {
    /// Identities are minted under the package, against an indexed bundle.
    Indexed { package: String },
    /// No bundle package or no bundle index, reported once per row as an
    /// advisory.
    Unresolvable(UnresolvedBundle),
}

/// Why the bundle cannot resolve reference items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnresolvedBundle {
    NoPackage,
    NoIndex,
}

impl UnresolvedBundle {
    fn reason(self) -> &'static str {
        match self {
            Self::NoPackage => "no-bundle-package",
            Self::NoIndex => "no-bundle-index",
        }
    }

    fn supplies_no(self) -> &'static str {
        match self {
            Self::NoPackage => "bundle package",
            Self::NoIndex => "bundle index",
        }
    }
}

impl ReferenceScope {
    fn new(raw: &str, ctx: &SemanticContext) -> Self {
        let state = match super::relations::bundle_package(ctx) {
            None => ScopeState::Unresolvable(UnresolvedBundle::NoPackage),
            Some(_) if ctx.bundle.artifacts.is_empty() => {
                ScopeState::Unresolvable(UnresolvedBundle::NoIndex)
            }
            Some(package) => ScopeState::Indexed {
                package: package.to_string(),
            },
        };
        Self {
            own: OwnDeclaration::from_raw(raw),
            state,
            declarations: std::cell::OnceCell::new(),
        }
    }

    fn declarations(&self, ctx: &SemanticContext) -> &Declarations {
        self.declarations
            .get_or_init(|| Declarations::new(ctx, &self.own))
    }
}

/// A model column whose items are declaration references.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReferenceColumn {
    TransitionEmits,
    StepConsumes,
    StepEmits,
    StageCapability,
    StageProcess,
}

impl ReferenceColumn {
    fn header(self) -> &'static str {
        match self {
            Self::TransitionEmits | Self::StepEmits => "Emits",
            Self::StepConsumes => "Consumes",
            Self::StageCapability => "Capability",
            Self::StageProcess => "Process",
        }
    }

    /// The model member whose construct `references` entry admits the cell.
    fn member(self) -> &'static str {
        match self {
            Self::TransitionEmits => "transitions",
            Self::StepConsumes | Self::StepEmits => "steps",
            Self::StageCapability | Self::StageProcess => "stage_capability_bindings",
        }
    }

    /// The verb whose `allowed_links` entry admits the cell.
    fn verb(self) -> &'static str {
        match self {
            Self::TransitionEmits | Self::StepEmits => "emits",
            Self::StepConsumes => "consumes",
            Self::StageCapability => "capability",
            Self::StageProcess => "process",
        }
    }

    /// A transition's `Emits` holds at most one reference.
    fn single(self) -> bool {
        match self {
            Self::TransitionEmits | Self::StageCapability | Self::StageProcess => true,
            Self::StepConsumes | Self::StepEmits => false,
        }
    }

    fn single_description(self) -> &'static str {
        match self {
            Self::TransitionEmits => "a transition emits at most one",
            Self::StageCapability => "a stage capability binding names one capability",
            Self::StageProcess => "a stage capability binding names one process",
            Self::StepConsumes | Self::StepEmits => "this cell accepts multiple references",
        }
    }

    /// The first admission source the module declares for the cell: the
    /// construct `references` entry, then the `allowed_links` entry, then
    /// none. Both are read through the relation vocabulary, which holds the
    /// roles; a context without one admits every declaration.
    fn admission(self, ctx: &SemanticContext) -> Admission<'_> {
        let Some(vocabulary) = ctx.relation_vocabulary.as_ref() else {
            return Admission::Any;
        };
        if let Some(roles) = ctx
            .construct_references
            .as_ref()
            .and_then(|c| c.roles(self.member()))
        {
            return Admission::Construct { roles, vocabulary };
        }
        match vocabulary.allowed_targets(self.verb()) {
            Some(tokens) => Admission::AllowedLinks { tokens, vocabulary },
            None => Admission::Any,
        }
    }
}

/// One reference cell as read.
enum ReferenceCell {
    /// An empty cell.
    Absent,
    /// Every item resolved, in cell order.
    Resolved(Vec<String>),
    /// The cell holds items and the bundle cannot resolve them.
    Unresolvable,
    /// An item failed; its error is recorded.
    Failed,
}

impl ReferenceCell {
    fn failed(&self) -> bool {
        matches!(self, Self::Failed)
    }

    fn unresolvable(&self) -> bool {
        matches!(self, Self::Unresolvable)
    }

    fn into_ids(self) -> Option<Vec<String>> {
        match self {
            Self::Resolved(ids) => Some(ids),
            Self::Absent | Self::Unresolvable | Self::Failed => None,
        }
    }
}

/// One model feature source for [`model_availability`].
pub(crate) struct ModelSource<'a> {
    /// The artifact declares a feature this source extracts.
    pub(crate) declared: bool,
    /// The source failed: its declarations are not carried.
    pub(crate) failed: bool,
    pub(crate) lossy: bool,
    /// The source could not resolve its declaration references at all.
    pub(crate) unresolved: Option<&'static str>,
    pub(crate) diagnostics: &'a [SemanticDiagnostic],
}

/// `availability.model` (FR-075 General): absent when no source declares a
/// feature; `unavailable` with the error loci when any declaring source
/// failed; `unavailable` with the reason when a source could not resolve its
/// declaration references; otherwise `available`.
pub(crate) fn model_availability(sources: &[ModelSource<'_>]) -> Option<KindAvailability> {
    let declaring: Vec<&ModelSource<'_>> = sources.iter().filter(|s| s.declared).collect();
    if declaring.is_empty() {
        return None;
    }
    if !declaring.iter().any(|s| s.failed) {
        if let Some(reason) = declaring.iter().find_map(|s| s.unresolved) {
            return Some(KindAvailability::unavailable(reason));
        }
        return Some(KindAvailability::available(
            declaring.iter().any(|s| s.lossy),
        ));
    }
    let failed: Vec<SemanticDiagnostic> = declaring
        .iter()
        .filter(|s| s.failed)
        .flat_map(|s| s.diagnostics.iter().cloned())
        .collect();
    Some(entry_errors(&failed))
}

/// `unavailable` with reason `entry-errors: lines <lines>`: the error lines
/// of `diagnostics`, ascending, deduplicated, joined with `, `.
pub(crate) fn entry_errors(diagnostics: &[SemanticDiagnostic]) -> KindAvailability {
    let mut loci: Vec<usize> = diagnostics
        .iter()
        .filter(|d| d.is_error())
        .filter_map(|d| d.line)
        .collect();
    loci.sort_unstable();
    loci.dedup();
    let loci: Vec<String> = loci.iter().map(usize::to_string).collect();
    KindAvailability::unavailable(format!("entry-errors: lines {}", loci.join(", ")))
}

impl ModelOutcome {
    /// The frontmatter and table source for [`model_availability`].
    #[implements("FR-075-AC-21")]
    pub(crate) fn source(&self) -> ModelSource<'_> {
        ModelSource {
            declared: self.declared,
            failed: self
                .diagnostics
                .iter()
                .enumerate()
                .any(|(index, diagnostic)| {
                    diagnostic.is_error() && !self.preserved_physical_conflicts.contains(&index)
                }),
            lossy: self.lossy,
            unresolved: self.unresolved,
            diagnostics: &self.diagnostics,
        }
    }
}

/// 1-based lines of the top-level frontmatter keys this module reads and
/// of each item under `relationships:`.
#[derive(Default)]
struct FrontmatterLines {
    id: Option<usize>,
    title: Option<usize>,
    abstract_type: Option<usize>,
    extent: Option<usize>,
    relationships: Option<usize>,
    items: Vec<usize>,
}

fn frontmatter_lines(lines: &[&str], header_lines: usize) -> FrontmatterLines {
    let mut out = FrontmatterLines::default();
    let mut in_relationships = false;
    for (i, raw) in lines.iter().enumerate().take(header_lines) {
        let line = i + 1;
        let text = raw.trim_end_matches('\r');
        let top_level = !text.starts_with(' ') && !text.starts_with('-') && !text.is_empty();
        if top_level {
            let key = text.split(':').next().unwrap_or("");
            in_relationships = key == "relationships";
            let slot = match key {
                "id" => &mut out.id,
                "title" => &mut out.title,
                "abstract" => &mut out.abstract_type,
                "extent" => &mut out.extent,
                "relationships" => &mut out.relationships,
                _ => continue,
            };
            slot.get_or_insert(line);
            continue;
        }
        if in_relationships && text.trim_start().starts_with("- ") {
            out.items.push(line);
        }
    }
    out
}

/// Read the frontmatter features; returns the first body line.
fn frontmatter_features(
    raw: &str,
    lines: &[&str],
    ctx: &SemanticContext,
    out: &mut ModelOutcome,
) -> usize {
    let fm = crate::parser::frontmatter::extract_frontmatter_ref(raw);
    let Some(map) = fm.frontmatter else {
        return 1;
    };
    let header = &raw[..raw.len().saturating_sub(fm.body.len())];
    let header_lines = header.split('\n').count();
    let at = frontmatter_lines(lines, header_lines);
    let identity = |key: &str, line: Option<usize>| {
        let value = map.get(key)?.as_str()?;
        let line = line?;
        Some(IdentityDecl {
            value: value.to_string(),
            source_span: line_span(ctx, lines, line),
        })
    };
    out.model.identity = identity("id", at.id);
    out.object = map
        .get("object")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    out.model.display_name = identity("title", at.title);

    if let Some(value) = map.get("abstract") {
        out.declared = true;
        let line = at.abstract_type.unwrap_or(1);
        if !ModelFeature::AbstractTypes.declared_by_mappings(ctx) {
            out.diagnostics.push(not_extractable(
                ctx,
                lines,
                ModelFeature::AbstractTypes,
                Section::Frontmatter,
                line,
            ));
        } else if let Some(flag) = value.as_bool() {
            out.model.abstract_type = Some(AbstractDecl {
                value: flag,
                source_span: line_span(ctx, lines, line),
            });
        } else {
            out.diagnostics.push(err(
                "semantic.invalid-model-cell",
                line,
                format!("abstract {value} is not a boolean"),
            ));
        }
    }

    if let Some(value) = map.get("extent") {
        out.declared = true;
        out.extent_declared = true;
        let line = at.extent.unwrap_or(1);
        if !ctx.declared_tables.declares(ModelFeature::Population) {
            out.diagnostics.push(not_extractable(
                ctx,
                lines,
                ModelFeature::Population,
                Section::Frontmatter,
                line,
            ));
        } else {
            match value.as_str().and_then(PopulationExtent::parse) {
                Some(extent) => out.population_extent = Some((extent, line)),
                None => out.diagnostics.push(err(
                    "semantic.invalid-model-cell",
                    line,
                    format!("extent {value} is neither closed nor open"),
                )),
            }
        }
    }

    if let Some(relationships) = map.get("relationships").and_then(Value::as_array) {
        let mut supertypes: Vec<SupertypeDecl> = Vec::new();
        for (i, rel) in relationships.iter().enumerate() {
            if rel.get("type").and_then(Value::as_str) != Some("specializes") {
                continue;
            }
            out.declared = true;
            let line = match at.items.get(i) {
                Some(line) if at.items.len() == relationships.len() => *line,
                _ => at.relationships.unwrap_or(1),
            };
            if !ModelFeature::Generalization.declared_by_mappings(ctx) {
                out.diagnostics.push(not_extractable(
                    ctx,
                    lines,
                    ModelFeature::Generalization,
                    Section::Frontmatter,
                    line,
                ));
                continue;
            }
            let Some(target) = rel.get("target").and_then(Value::as_str) else {
                out.diagnostics.push(err(
                    "semantic.invalid-model-cell",
                    line,
                    "a specializes relationship carries no string target",
                ));
                continue;
            };
            if supertypes.iter().any(|s| s.target == target) {
                out.diagnostics.push(err(
                    "semantic.duplicate-model-entry",
                    line,
                    format!("specializes {target} is declared twice"),
                ));
                continue;
            }
            supertypes.push(SupertypeDecl {
                target: target.to_string(),
                source_span: line_span(ctx, lines, line),
            });
        }
        if !supertypes.is_empty() {
            out.model.supertypes = Some(supertypes);
        }
    }
    header_lines.max(1)
}

fn block_line(block: &Block) -> usize {
    match block {
        Block::Table(t) => t.line,
        Block::Fence(f) => f.open_line,
        Block::List { line } => *line,
    }
}

#[implements("FR-075-AC-31")]
#[implements("FR-075-AC-21")]
#[implements("FR-075-AC-32")]
#[implements("FR-075-AC-34")]
#[implements("FR-081-AC-24")]
fn table_features(
    lines: &[&str],
    body_start: usize,
    ctx: &SemanticContext,
    refs: ModelRefs<'_>,
    own_operations: &[String],
    scope: &ReferenceScope,
    out: &mut ModelOutcome,
) {
    let headings = level2_headings(lines);
    let preamble_end = headings.first().map_or(lines.len() + 1, |h| h.1);
    let refuse = |out: &mut ModelOutcome, feature, section, line| {
        out.declared = true;
        out.diagnostics
            .push(not_extractable(ctx, lines, feature, section, line));
    };
    let mut read: Vec<ModelFeature> = Vec::new();
    let mut failed: Vec<ModelFeature> = Vec::new();
    for block in blocks_in(lines, body_start, preamble_end) {
        if let Block::Table(table) = &block {
            if let Some(spec) = TableSpec::for_columns(&table.headers) {
                refuse_table(out, ctx, lines, table, spec.feature, Section::Preamble);
                failed.push(spec.feature);
            } else if is_typed_prefix(&table.headers) {
                // A typed Properties table with feature columns outside
                // `## Properties` declares features no extractor reads.
                for column in feature_columns(&table.headers, ctx).unwrap_or_default() {
                    refuse(out, column.feature(), Section::Preamble, table.line);
                }
            }
        }
    }

    for (heading, start, end) in &headings {
        let owners: Vec<&DeclaredTable> = ctx.declared_tables.for_section(heading).collect();
        let blocks = blocks_in(lines, start + 1, *end);
        if heading == "Members"
            && ctx.object_type_name().or(out.object.as_deref()) == Some("aggregate_root")
            && super::relations::located_relationships(ctx)
        {
            for block in &blocks {
                if let Block::Table(table) = block {
                    let mut diagnostic = not_extractable(
                        ctx,
                        lines,
                        ModelFeature::Members,
                        Section::Heading(heading),
                        table.line,
                    );
                    diagnostic.reason = Some("aggregate-members-table".into());
                    diagnostic.message = format!(
                        "artifact {} declares an aggregate Members table; declare members through composite rows in `## Relationships`",
                        ctx.path,
                    );
                    out.diagnostics.push(diagnostic);
                }
            }
            continue;
        }
        let Some(first_owner) = owners.first() else {
            for block in &blocks {
                if let Block::Table(table) = block {
                    if let Some(spec) = TableSpec::for_columns(&table.headers) {
                        refuse_table(
                            out,
                            ctx,
                            lines,
                            table,
                            spec.feature,
                            Section::Heading(heading),
                        );
                        failed.push(spec.feature);
                    } else if heading != PROPERTIES_SECTION && has_link_column(table, ctx) {
                        // The links of such a table reach no field.
                        refuse(
                            out,
                            ModelFeature::FieldLinks,
                            Section::Heading(heading),
                            table.line,
                        );
                    }
                }
            }
            continue;
        };
        for line in rows_outside(lines, start + 1, *end, &blocks) {
            out.declared = true;
            out.diagnostics.push(row_outside_table(
                ctx,
                lines,
                Section::Heading(heading),
                first_owner.feature.name(),
                line,
            ));
            failed.push(first_owner.feature);
        }
        for block in &blocks {
            if ctx.declared_sections.contains(heading)
                && matches!(block, Block::Fence(_) | Block::List { .. })
            {
                continue;
            }
            let owner = match block {
                Block::Table(table) => owners.iter().find(|o| o.conforms(table)),
                Block::Fence(_) | Block::List { .. } => None,
            };
            let (Some(owner), Block::Table(table)) = (owner, block) else {
                match block {
                    Block::Table(table) => refuse_table(
                        out,
                        ctx,
                        lines,
                        table,
                        first_owner.feature,
                        Section::Heading(heading),
                    ),
                    _ => refuse(
                        out,
                        first_owner.feature,
                        Section::Heading(heading),
                        block_line(block),
                    ),
                }
                failed.push(first_owner.feature);
                continue;
            };
            out.declared = true;
            if read.contains(&owner.feature) {
                out.diagnostics.push(err(
                    "semantic.duplicate-section",
                    table.line,
                    format!("a second {} table; one per artifact", owner.feature.name()),
                ));
                failed.push(owner.feature);
                continue;
            }
            if let Some(other) = owner
                .feature
                .is_systems()
                .then(|| read.iter().find(|f| f.is_systems()))
                .flatten()
            {
                out.diagnostics.push(err(
                    "semantic.duplicate-section",
                    table.line,
                    format!(
                        "a {} table beside the {} table; one systems-model table per artifact",
                        owner.feature.name(),
                        other.name()
                    ),
                ));
                failed.push(owner.feature);
                continue;
            }
            if matches!(owner.feature, ModelFeature::Dimension | ModelFeature::Unit)
                && read.iter().any(|feature| {
                    matches!(feature, ModelFeature::Dimension | ModelFeature::Unit)
                        && *feature != owner.feature
                })
            {
                let diagnostic = err(
                    "semantic.duplicate-section",
                    table.line,
                    format!(
                        "a {} table beside a dimension or unit table; one physical type table per artifact",
                        owner.feature.name()
                    ),
                );
                out.preserved_physical_conflicts.push(out.diagnostics.len());
                out.diagnostics.push(diagnostic);
                continue;
            }
            read.push(owner.feature);
            let Some(spec) = TableSpec::of(owner.feature) else {
                continue;
            };
            let before = out.diagnostics.len();
            let Some(read) = spec.read else {
                let mut d = err(
                    "semantic.feature-not-extractable",
                    table.line,
                    format!(
                        "artifact {} declares a {} table at line {}; this engine does not extract it",
                        ctx.path,
                        spec.feature.name(),
                        table.line
                    ),
                )
                .with_reason(spec.feature.name());
                d.source_span = Some(line_span(ctx, lines, table.line));
                d.section = Some(Section::Heading(heading).label());
                out.diagnostics.push(d);
                failed.push(spec.feature);
                continue;
            };
            read(&mut TableRead {
                feature: spec.feature,
                table,
                section: heading,
                lines,
                ctx,
                out,
                keys: Vec::new(),
                own_operations,
                scope,
            });
            if out.diagnostics[before..].iter().any(|d| d.is_error()) {
                failed.push(spec.feature);
            }
        }
    }
    if let Some((_, line)) = out.population_extent {
        if out.model.population.is_none() && !failed.contains(&ModelFeature::Population) {
            out.diagnostics.push(err(
                "semantic.invalid-model-cell",
                line,
                "frontmatter `extent` belongs to a population, and the artifact has no `Type` table",
            ));
        }
    }
    settle_stage_children(out, ctx);
    check_transitions(refs, failed.contains(&ModelFeature::States), out);
    if !failed.contains(&ModelFeature::Features) {
        check_features(refs, out);
    }
}

/// A transition `Guard` cell as classified by its text.
enum Guard {
    Absent,
    Reference(String),
    Expression(Expression),
}

/// The reader state for one declared model table.
pub(super) struct TableRead<'a> {
    pub(super) feature: ModelFeature,
    pub(super) table: &'a Table,
    /// The `##` heading the table sits under.
    section: &'a str,
    lines: &'a [&'a str],
    pub(super) ctx: &'a SemanticContext,
    pub(super) out: &'a mut ModelOutcome,
    /// Row keys seen so far, for `semantic.duplicate-model-entry`.
    keys: Vec<String>,
    /// This artifact's own declared operation names, from
    /// `clauses::declared_operation_names` — the `### <name>` headings under
    /// `## Operations`, regardless of whether any operation's body parses
    /// cleanly. **Not** `ModelRefs.operation_names` (`extract_operations`'s
    /// filtered output, `None` whenever any operation anywhere in the
    /// document has an error): a self-reference must not refuse `<member>`
    /// because some *other* operation has a malformed body. What an
    /// allocation `Source` self-reference `<own-id>/<member>` checks
    /// `<member>` against (FR-075 Inputs).
    own_operations: &'a [String],
    /// What declaration references resolve against.
    pub(super) scope: &'a ReferenceScope,
}

impl<'a> TableRead<'a> {
    /// This artifact's own declared operation names, empty when it declared
    /// no `## Operations` section.
    pub(super) fn own_operations(&self) -> &'a [String] {
        self.own_operations
    }

    /// The index of the header `column`, `None` when the table omits it.
    fn column(&self, column: &str) -> Option<usize> {
        self.table
            .headers
            .iter()
            .position(|h| strip_ticks(h) == column)
    }

    /// The cell under `column`, empty when the column is absent (declared
    /// optional) or the row is short.
    pub(super) fn cell<'c>(&self, cells: &'c [String], column: &str) -> &'c str {
        self.column(column)
            .and_then(|i| cells.get(i))
            .map_or("", |c| strip_ticks(c))
    }

    /// The `Guard` cell of the row at `line`: absent when empty, a clause-id
    /// reference when one `Identifier`, otherwise one opaque expression whose
    /// span covers the cell's source bytes (FR-071 "Inline expressions").
    fn guard(&self, cells: &[String], line: usize) -> Guard {
        let text = self.cell(cells, "Guard");
        if text.is_empty() {
            return Guard::Absent;
        }
        if is_identifier(text) {
            return Guard::Reference(text.to_string());
        }
        // A non-empty Guard cell came from this column of this row's source
        // line, so both lookups succeed.
        let index = self
            .column("Guard")
            .expect("a non-empty Guard cell has a column");
        let (_, columns) = split_row_spans(self.lines[line - 1])
            .into_iter()
            .nth(index)
            .expect("the Guard cell was split from this source line");
        Guard::Expression(Expression::new(text, text_span(self.ctx, line, columns)))
    }

    /// The cell under `column` as authored, trimmed, with no backticks
    /// stripped: a reference cell strips them per item.
    fn raw_cell<'c>(&self, cells: &'c [String], column: &str) -> &'c str {
        self.column(column)
            .and_then(|i| cells.get(i))
            .map_or("", |c| c.trim())
    }

    /// A declaration-reference diagnostic at the row: its span, section and
    /// a message naming the artifact path, section, feature and item.
    fn reference_diagnostic(
        &self,
        code: &str,
        severity: SemanticSeverity,
        reason: Option<&str>,
        line: usize,
        detail: impl std::fmt::Display,
    ) -> SemanticDiagnostic {
        let section = Section::Heading(self.section);
        let mut d = SemanticDiagnostic::new(
            code,
            severity,
            line,
            format!(
                "artifact {} declares {} in {} at line {line}: {detail}",
                self.ctx.path,
                self.feature.name(),
                section.display(),
            ),
        );
        d.reason = reason.map(str::to_string);
        d.source_span = Some(self.span(line));
        d.section = Some(section.label());
        d
    }

    fn reference_error(
        &mut self,
        code: &str,
        reason: Option<&str>,
        line: usize,
        detail: impl std::fmt::Display,
    ) {
        let d = self.reference_diagnostic(code, SemanticSeverity::Error, reason, line, detail);
        self.out.diagnostics.push(d);
    }

    /// Read one reference cell (FR-075 Declaration references).
    #[implements("FR-075-AC-31")]
    fn references(
        &mut self,
        cells: &[String],
        column: ReferenceColumn,
        line: usize,
    ) -> ReferenceCell {
        let raw = self.raw_cell(cells, column.header());
        if raw.is_empty() {
            return ReferenceCell::Absent;
        }
        let header = column.header();
        let items: Vec<&str> = raw.split(',').map(strip_ticks).collect();
        if items.iter().any(|item| item.is_empty()) {
            self.reference_error(
                "semantic.invalid-model-cell",
                Some("empty-item"),
                line,
                format_args!("the {header} cell {raw:?} holds an empty item"),
            );
            return ReferenceCell::Failed;
        }
        if column.single() && items.len() > 1 {
            self.reference_error(
                "semantic.invalid-model-cell",
                Some("too-many-references"),
                line,
                format_args!(
                    "the {header} cell {raw:?} names {} declarations; {}",
                    items.len(),
                    column.single_description()
                ),
            );
            return ReferenceCell::Failed;
        }
        let scope = self.scope;
        let ctx = self.ctx;
        let package = match &scope.state {
            ScopeState::Unresolvable(_) => return ReferenceCell::Unresolvable,
            ScopeState::Indexed { package } => package,
        };
        let admission = column.admission(ctx);
        let mut resolved: Vec<String> = Vec::new();
        let mut failed = false;
        for item in items {
            match resolve_reference(
                ctx,
                package,
                &scope.own,
                scope.declarations(ctx),
                item,
                admission,
            ) {
                Ok(reference) if resolved.contains(&reference.identity) => {
                    failed = true;
                    self.reference_error(
                        "semantic.duplicate-model-entry",
                        Some("repeated-reference"),
                        line,
                        format_args!(
                            "{header} item {item:?} names {}, which the cell already names",
                            reference.identity
                        ),
                    );
                }
                Ok(reference) => {
                    if let Some(target_span) = reference.source_span {
                        self.out.resolved_references.push(ResolvedReference {
                            identity: reference.identity.clone(),
                            reference_span: self.span(line),
                            target_span,
                        });
                    }
                    resolved.push(reference.identity);
                }
                Err(ReferenceRefusal::UnknownName) => {
                    failed = true;
                    self.reference_error(
                        "semantic.unknown-reference",
                        Some("unknown-name"),
                        line,
                        format_args!("{header} item {item:?} names no declaration of the bundle"),
                    );
                }
                Err(ReferenceRefusal::UnknownId) => {
                    failed = true;
                    self.reference_error(
                        "semantic.unknown-reference",
                        Some("unknown-id"),
                        line,
                        format_args!(
                            "{header} item {item:?} names no id in the selected imported bundle"
                        ),
                    );
                }
                Err(ReferenceRefusal::KindMismatch(target_span)) => {
                    failed = true;
                    let mut diagnostic = self.reference_diagnostic(
                        "semantic.reference-kind-mismatch",
                        SemanticSeverity::Error,
                        None,
                        line,
                        format_args!(
                            "{header} item {item:?} names no declaration of an object type the {} {} admits",
                            column.member(),
                            column.verb()
                        ),
                    );
                    diagnostic.target_span = target_span;
                    self.out.diagnostics.push(diagnostic);
                }
                Err(ReferenceRefusal::Ambiguous(ids)) => {
                    failed = true;
                    self.reference_error(
                        "semantic.ambiguous-reference",
                        None,
                        line,
                        format_args!(
                            "{header} item {item:?} names more than one declaration: {}",
                            ids.join(", ")
                        ),
                    );
                }
            }
        }
        if failed {
            ReferenceCell::Failed
        } else {
            ReferenceCell::Resolved(resolved)
        }
    }

    /// Settle a row's reference cells: `false` when one failed. A row whose
    /// items the bundle cannot resolve gets one advisory and makes the model
    /// unavailable with its reason.
    fn settle_references(&mut self, line: usize, cells: &[&ReferenceCell]) -> bool {
        if cells.iter().any(|c| c.failed()) {
            return false;
        }
        if let (true, ScopeState::Unresolvable(why)) =
            (cells.iter().any(|c| c.unresolvable()), &self.scope.state)
        {
            let d = self.reference_diagnostic(
                "semantic.unresolved-target",
                SemanticSeverity::Advisory,
                Some(why.reason()),
                line,
                format_args!(
                    "its declaration references are not resolved: this surface supplies no {}",
                    why.supplies_no()
                ),
            );
            self.out.diagnostics.push(d);
            self.out.unresolved = Some(why.reason());
        }
        true
    }

    pub(super) fn span(&self, line: usize) -> SourceLocus {
        line_span(self.ctx, self.lines, line)
    }

    pub(super) fn error(&mut self, code: &str, line: usize, message: impl Into<String>) {
        self.out.diagnostics.push(err(code, line, message));
    }

    pub(super) fn error_with_target(
        &mut self,
        code: &str,
        line: usize,
        message: impl Into<String>,
        target_span: SourceLocus,
    ) {
        let mut diagnostic = err(code, line, message);
        diagnostic.source_span = Some(self.span(line));
        diagnostic.target_span = Some(target_span);
        self.out.diagnostics.push(diagnostic);
    }

    pub(super) fn error_with_reason(
        &mut self,
        code: &str,
        line: usize,
        message: impl Into<String>,
        reason: &str,
    ) {
        let mut diagnostic = err(code, line, message);
        diagnostic.reason = Some(reason.to_string());
        diagnostic.source_span = Some(self.span(line));
        self.out.diagnostics.push(diagnostic);
    }

    fn identifier(&mut self, text: &str, what: &str, line: usize) -> bool {
        let ok = is_identifier(text);
        if !ok {
            self.error(
                "semantic.invalid-model-cell",
                line,
                format!("{what} {text:?} is not an Identifier"),
            );
        }
        ok
    }

    fn non_empty(&mut self, text: &str, what: &str, line: usize) -> bool {
        let ok = !text.is_empty();
        if !ok {
            self.error(
                "semantic.invalid-model-cell",
                line,
                format!("a {} row names no {what}", self.feature.name()),
            );
        }
        ok
    }

    /// Record `key`; false (with the diagnostic) when already seen.
    fn fresh(&mut self, key: &str, line: usize) -> bool {
        if self.keys.iter().any(|k| k == key) {
            let message = format!("{} {key} is declared twice", self.feature.name());
            self.error("semantic.duplicate-model-entry", line, message);
            return false;
        }
        self.keys.push(key.to_string());
        true
    }
}

#[implements("FR-075-AC-16")]
fn read_dimension(r: &mut TableRead<'_>) {
    let table = r.table;
    if table.rows.len() != 1 {
        if table.rows.is_empty() {
            r.error(
                "semantic.invalid-model-cell",
                table.line,
                "a dimension table requires one Base row",
            );
        } else {
            for (line, _) in table.rows.iter().skip(1) {
                r.error(
                    "semantic.duplicate-model-entry",
                    *line,
                    "dimension Base is declared more than once",
                );
            }
        }
        return;
    }
    let (line, cells) = &table.rows[0];
    let base = r.cell(cells, "Base");
    let Some(value) = (match base {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }) else {
        r.error(
            "semantic.invalid-model-cell",
            *line,
            format!("Base {base:?} is not `true` or `false`"),
        );
        return;
    };
    r.out.model.dimension = Some(DimensionDecl {
        base: value,
        source_span: r.span(*line),
    });
}

#[implements("FR-075-AC-17")]
fn read_terms(r: &mut TableRead<'_>) {
    let mut entries = Vec::new();
    for (line, cells) in &r.table.rows {
        let token = r.cell(cells, "Dimension");
        let exponent = r.cell(cells, "Exponent");
        let Some(dimension) = resolve_dimension_or_unit(r, token, TokenKind::Dimension, *line)
        else {
            continue;
        };
        if !r.fresh(dimension.target.as_str(), *line) {
            continue;
        }
        let Some(exponent) = canonical_integer(exponent) else {
            r.error(
                "semantic.invalid-model-cell",
                *line,
                format!("Exponent {exponent:?} is not a canonical integer"),
            );
            continue;
        };
        entries.push(DimensionTermDecl {
            dimension,
            exponent,
            source_span: r.span(*line),
        });
    }
    r.out.model.terms = Some(entries);
}

#[implements("FR-075-AC-18")]
fn read_unit(r: &mut TableRead<'_>) {
    let table = r.table;
    if table.rows.len() != 1 {
        if table.rows.is_empty() {
            r.error(
                "semantic.invalid-model-cell",
                table.line,
                "a unit table requires one declaration row",
            );
        } else {
            for (line, _) in table.rows.iter().skip(1) {
                r.error(
                    "semantic.duplicate-model-entry",
                    *line,
                    "a unit declaration appears more than once",
                );
            }
        }
        return;
    }
    let (line, cells) = &table.rows[0];
    let dimension_token = r.cell(cells, "Dimension");
    let target_token = r.cell(cells, "Target");
    let scale = r.cell(cells, "Scale");
    let offset = r.cell(cells, "Offset");

    let Some(dimension) =
        resolve_dimension_or_unit(r, dimension_token, TokenKind::Dimension, *line)
    else {
        return;
    };
    let target = if target_token.is_empty() {
        None
    } else {
        let Some(target) = resolve_dimension_or_unit(r, target_token, TokenKind::Unit, *line)
        else {
            return;
        };
        Some(target)
    };
    if !canonical_rational(scale) {
        r.error(
            "semantic.invalid-model-cell",
            *line,
            format!("Scale {scale:?} is not a canonical rational"),
        );
        return;
    }
    if !canonical_rational(offset) {
        r.error(
            "semantic.invalid-model-cell",
            *line,
            format!("Offset {offset:?} is not a canonical rational"),
        );
        return;
    }
    r.out.model.unit = Some(UnitDecl {
        dimension,
        target,
        scale: scale.to_string(),
        offset: offset.to_string(),
        source_span: r.span(*line),
    });
}

#[implements("FR-075-AC-17")]
#[implements("FR-075-AC-18")]
fn resolve_dimension_or_unit(
    r: &mut TableRead<'_>,
    text: &str,
    kind: TokenKind,
    line: usize,
) -> Option<TypeRef> {
    let Some(token) = UnitToken::parse(text) else {
        r.error_with_reason(
            "semantic.invalid-type-token",
            line,
            format!(
                "{} token {text:?} is not an Identifier or qualified token",
                kind_name(kind)
            ),
            "invalid-token",
        );
        return None;
    };
    let token_name = token.name();
    let identity = match resolve_token(r.ctx, kind, token) {
        Resolution::Resolved(identity) => identity,
        Resolution::Ambiguous(message) => {
            r.error("semantic.ambiguous-type", line, message);
            return None;
        }
        Resolution::Unresolved { reason } => {
            let package = r.ctx.identity_package();
            let identity = format!("ix://{package}/unresolved/{token_name}");
            let diagnostic = r.reference_diagnostic(
                "semantic.unresolved-type",
                SemanticSeverity::Advisory,
                Some(reason.as_str()),
                line,
                format_args!("{} token {text:?} cannot be resolved", kind_name(kind)),
            );
            r.out.diagnostics.push(diagnostic);
            r.out.lossy = true;
            identity
        }
    };
    if let Some(target_span) = type_target_span(&r.ctx.bundle, &identity) {
        r.out.resolved_references.push(ResolvedReference {
            identity: identity.clone(),
            reference_span: r.span(line),
            target_span,
        });
    }
    Some(TypeRef {
        target: TypeRefTarget::SemanticId(identity),
        multiplicity: None,
        unit: None,
        decimal: None,
    })
}

#[implements("FR-075-AC-17")]
#[implements("FR-075-AC-18")]
fn type_target_span(bundle: &super::context::BundleIndex, identity: &str) -> Option<SourceLocus> {
    let remainder = identity.strip_prefix("ix://")?;
    let (package, type_id) = remainder.split_once("/type/")?;
    bundle
        .artifacts
        .iter()
        .find(|artifact| artifact.id == type_id && bundle.package == package)
        .and_then(|artifact| artifact.source_span.clone())
        .or_else(|| {
            bundle
                .imported_artifacts
                .iter()
                .find(|artifact| artifact.id == type_id && artifact.package == package)
                .and_then(|artifact| artifact.source_span.clone())
        })
}

fn kind_name(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Dimension => "dimension",
        TokenKind::Unit => "unit",
    }
}

#[implements("FR-075-AC-17")]
fn canonical_integer(text: &str) -> Option<serde_json::Number> {
    if !canonical_integer_syntax(text) {
        return None;
    }
    serde_json::from_str(text).ok()
}

#[implements("FR-075-AC-18")]
fn canonical_rational(text: &str) -> bool {
    if canonical_integer_syntax(text) {
        return true;
    }
    let Some((numerator, denominator)) = text.split_once('/') else {
        return false;
    };
    if denominator.contains('/') {
        return false;
    }
    if !canonical_integer_syntax(numerator) {
        return false;
    }
    if !canonical_integer_syntax(denominator) {
        return false;
    }
    let numerator_abs = numerator.strip_prefix('-').unwrap_or(numerator);
    let Ok(numerator) = numerator_abs.parse::<BigInt>() else {
        return false;
    };
    let Ok(denominator) = denominator.parse::<BigInt>() else {
        return false;
    };
    if denominator < BigInt::from(2) || numerator == BigInt::from(0) {
        return false;
    }
    gcd_bigint(numerator, denominator) == BigInt::from(1)
}

#[implements("FR-075-AC-18")]
fn canonical_integer_syntax(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'))
        && text != "-0"
}

#[implements("FR-075-AC-18")]
fn gcd_bigint(mut a: BigInt, mut b: BigInt) -> BigInt {
    while b != BigInt::from(0) {
        let remainder = &a % &b;
        a = b;
        b = remainder;
    }
    a
}

fn optional(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_string())
}

fn read_enum(r: &mut TableRead<'_>, key: &str) -> Vec<EnumValueDecl> {
    let table = r.table;
    let what = key.to_ascii_lowercase();
    let mut entries = Vec::new();
    for (line, cells) in &table.rows {
        let value = r.cell(cells, key);
        if !r.identifier(value, &what, *line) || !r.fresh(value, *line) {
            continue;
        }
        entries.push(EnumValueDecl {
            value: value.to_string(),
            doc: optional(r.cell(cells, "Description")),
            source_span: r.span(*line),
        });
    }
    entries
}

fn read_values(r: &mut TableRead<'_>) {
    let entries = read_enum(r, "Value");
    r.out.model.values = Some(entries);
}

fn read_states(r: &mut TableRead<'_>) {
    let entries = read_enum(r, "State");
    r.out.model.states = Some(entries);
}

fn read_transitions(r: &mut TableRead<'_>) {
    let table = r.table;
    let mut entries = Vec::new();
    for (line, cells) in &table.rows {
        let (from, to, trigger) = (
            r.cell(cells, "From"),
            r.cell(cells, "To"),
            r.cell(cells, "Trigger"),
        );
        let ok = r.identifier(from, "from state", *line)
            & r.identifier(to, "to state", *line)
            & r.identifier(trigger, "trigger", *line);
        if !ok {
            continue;
        }
        let emits = r.references(cells, ReferenceColumn::TransitionEmits, *line);
        if !r.settle_references(*line, &[&emits]) {
            continue;
        }
        let (guard, guard_expression) = match r.guard(cells, *line) {
            Guard::Absent => (None, None),
            Guard::Reference(id) => (Some(id), None),
            Guard::Expression(expression) => {
                r.out.diagnostics.push(SemanticDiagnostic::new(
                    "semantic.expression-unchecked",
                    SemanticSeverity::Advisory,
                    *line,
                    "the transition `Guard` expression is carried unchecked",
                ));
                r.out.lossy = true;
                (None, Some(expression))
            }
        };
        entries.push(TransitionDecl {
            from: from.to_string(),
            to: to.to_string(),
            trigger: trigger.to_string(),
            guard,
            guard_expression,
            emits: emits.into_ids().and_then(|ids| ids.into_iter().next()),
            source_span: r.span(*line),
        });
    }
    r.out.model.transitions = Some(entries);
}

fn read_steps(r: &mut TableRead<'_>) {
    let table = r.table;
    let mut entries = Vec::new();
    for (line, cells) in &table.rows {
        let name = r.cell(cells, "Step");
        let kind = match r.cell(cells, "Kind").parse::<StepKind>() {
            Ok(kind) => Some(kind),
            Err(unknown) => {
                r.error("semantic.invalid-model-cell", *line, unknown.to_string());
                None
            }
        };
        let named = r.identifier(name, "step", *line);
        let (Some(kind), true) = (kind, named) else {
            continue;
        };
        if !r.fresh(name, *line) {
            continue;
        }
        let consumes = r.references(cells, ReferenceColumn::StepConsumes, *line);
        let emits = r.references(cells, ReferenceColumn::StepEmits, *line);
        if !r.settle_references(*line, &[&consumes, &emits]) {
            continue;
        }
        entries.push(StepDecl {
            name: name.to_string(),
            kind,
            consumes: consumes.into_ids(),
            emits: emits.into_ids(),
            doc: optional(r.cell(cells, "Description")),
            source_span: r.span(*line),
        });
    }
    r.out.model.steps = Some(entries);
}

fn read_members(r: &mut TableRead<'_>) {
    let table = r.table;
    let mut entries = Vec::new();
    for (line, cells) in &table.rows {
        let target = r.cell(cells, "Member");
        if !r.non_empty(target, "member", *line) {
            continue;
        }
        let Some(multiplicity) =
            map_multiplicity(r.cell(cells, "Multiplicity"), *line, &mut r.out.diagnostics)
        else {
            continue;
        };
        if !r.fresh(target, *line) {
            continue;
        }
        entries.push(MemberDecl {
            target: target.to_string(),
            multiplicity,
            source_span: r.span(*line),
        });
    }
    r.out.model.members = Some(entries);
}

fn read_vocabulary(r: &mut TableRead<'_>) {
    let table = r.table;
    let mut entries = Vec::new();
    for (line, cells) in &table.rows {
        let term = r.cell(cells, "Term");
        if !r.non_empty(term, "term", *line) || !r.fresh(term, *line) {
            continue;
        }
        entries.push(TermDecl {
            term: term.to_string(),
            doc: optional(r.cell(cells, "Description")),
            source_span: r.span(*line),
        });
    }
    r.out.model.vocabulary = Some(entries);
}

fn read_features(r: &mut TableRead<'_>) {
    let table = r.table;
    let mut entries = Vec::new();
    for (line, cells) in &table.rows {
        let name = r.cell(cells, "Feature");
        let kind = match r.cell(cells, "Kind").parse::<FeatureKind>() {
            Ok(kind) => Some(kind),
            Err(unknown) => {
                r.error("semantic.invalid-model-cell", *line, unknown.to_string());
                None
            }
        };
        let named = r.identifier(name, "feature", *line);
        let (Some(kind), true) = (kind, named) else {
            continue;
        };
        if !r.fresh(name, *line) {
            continue;
        }
        entries.push(FeatureOrderDecl {
            name: name.to_string(),
            kind,
            source_span: r.span(*line),
        });
    }
    r.out.features_line = Some(table.line);
    r.out.model.feature_order = Some(entries);
}

#[implements("FR-075-AC-31")]
fn read_stages(r: &mut TableRead<'_>) {
    let mut entries = Vec::new();
    for (line, cells) in &r.table.rows {
        let (id, name, value) = (
            r.cell(cells, "Stage ID"),
            r.cell(cells, "Name"),
            r.cell(cells, "Value"),
        );
        let id_ok = r.non_empty(id, "stage id", *line) && r.fresh(id, *line);
        let name_ok = r.non_empty(name, "stage name", *line);
        let value_ok = r.non_empty(value, "stage value", *line);
        let order = match r.cell(cells, "Order").parse::<u64>() {
            Ok(0) => {
                r.error(
                    "semantic.invalid-model-cell",
                    *line,
                    "stage order must be a positive integer",
                );
                None
            }
            Ok(order) => Some(order),
            Err(_) => {
                r.error(
                    "semantic.invalid-model-cell",
                    *line,
                    "stage order must be a positive integer",
                );
                None
            }
        };
        if let (true, true, true, Some(order)) = (id_ok, name_ok, value_ok, order) {
            entries.push(ValueStageDecl {
                id: id.to_string(),
                name: name.to_string(),
                order,
                value: value.to_string(),
                outcomes: Vec::new(),
                source_span: r.span(*line),
            });
        }
    }
    for (index, stage) in entries.iter().enumerate() {
        let expected = index as u64 + 1;
        if stage.order != expected {
            r.error(
                "semantic.invalid-model-cell",
                stage.source_span.start_line,
                format!("stage order must be contiguous from 1 in table row order; expected {expected}, found {}", stage.order),
            );
            break;
        }
    }
    r.out.model.stages = Some(entries);
}

#[implements("FR-075-AC-31")]
fn read_stage_capability_bindings(r: &mut TableRead<'_>) {
    let mut entries = Vec::new();
    for (line, cells) in &r.table.rows {
        let stage_id = r.cell(cells, "Stage ID");
        let stage_ok = r.non_empty(stage_id, "stage id", *line);
        let capability_ok = r.non_empty(r.cell(cells, "Capability"), "capability", *line);
        let process_ok = r.non_empty(r.cell(cells, "Process"), "process", *line);
        let capability = r.references(cells, ReferenceColumn::StageCapability, *line);
        let process = r.references(cells, ReferenceColumn::StageProcess, *line);
        if !r.settle_references(*line, &[&capability, &process])
            || !stage_ok
            || !capability_ok
            || !process_ok
        {
            continue;
        }
        if let (Some(capability), Some(process)) = (
            capability
                .into_ids()
                .and_then(|mut ids| ids.drain(..).next()),
            process.into_ids().and_then(|mut ids| ids.drain(..).next()),
        ) {
            entries.push(StageCapabilityBindingDecl {
                stage_id: stage_id.to_string(),
                capability,
                process,
                source_span: r.span(*line),
            });
        }
    }
    r.out.model.stage_capability_bindings = Some(entries);
}

#[implements("FR-075-AC-31")]
fn read_stage_outcomes(r: &mut TableRead<'_>) {
    let mut seen = Vec::<(String, String)>::new();
    for (line, cells) in &r.table.rows {
        let (stage_id, id, name) = (
            r.cell(cells, "Stage ID"),
            r.cell(cells, "Outcome ID"),
            r.cell(cells, "Name"),
        );
        let doc = r.cell(cells, "Description");
        let ok = r.non_empty(stage_id, "stage id", *line)
            & r.non_empty(id, "outcome id", *line)
            & r.non_empty(name, "outcome name", *line)
            & r.non_empty(doc, "outcome description", *line);
        if ok {
            let key = (stage_id.to_string(), id.to_string());
            if seen.contains(&key) {
                r.error_with_reason(
                    "semantic.duplicate-model-entry",
                    *line,
                    format!("stage {} outcome {} is declared twice", key.0, key.1),
                    "duplicate-stage-outcome-id",
                );
                continue;
            }
            seen.push(key);
            r.out.pending_stage_outcomes.push(PendingStageOutcome {
                stage_id: stage_id.to_string(),
                outcome: ValueStageOutcomeDecl {
                    id: id.to_string(),
                    name: name.to_string(),
                    doc: doc.to_string(),
                    source_span: r.span(*line),
                },
            });
        }
    }
}

#[implements("FR-075-AC-31")]
fn settle_stage_children(out: &mut ModelOutcome, ctx: &SemanticContext) {
    let stage_ids: Vec<String> = out
        .model
        .stages
        .as_ref()
        .into_iter()
        .flatten()
        .map(|stage| stage.id.clone())
        .collect();
    for pending in out.pending_stage_outcomes.drain(..) {
        if stage_ids.contains(&pending.stage_id) {
            if let Some(stage) = out
                .model
                .stages
                .as_mut()
                .and_then(|stages| stages.iter_mut().find(|stage| stage.id == pending.stage_id))
            {
                stage.outcomes.push(pending.outcome);
            }
        } else {
            let mut diagnostic = SemanticDiagnostic::new(
                "semantic.unknown-reference",
                SemanticSeverity::Error,
                pending.outcome.source_span.start_line,
                format!(
                    "artifact {} stage outcome references unknown stage id {:?}",
                    ctx.path, pending.stage_id
                ),
            );
            diagnostic.reason = Some(
                if stage_ids.is_empty() {
                    "missing-stage-id"
                } else {
                    "unknown-stage-id"
                }
                .to_string(),
            );
            diagnostic.source_span = Some(pending.outcome.source_span);
            diagnostic.section = Some("Stage Outcomes".to_string());
            out.diagnostics.push(diagnostic);
        }
    }
    if let Some(bindings) = out.model.stage_capability_bindings.take() {
        let mut valid = Vec::with_capacity(bindings.len());
        for binding in bindings {
            if stage_ids.contains(&binding.stage_id) {
                valid.push(binding);
            } else {
                let mut diagnostic = SemanticDiagnostic::new(
                    "semantic.unknown-reference",
                    SemanticSeverity::Error,
                    binding.source_span.start_line,
                    format!(
                        "artifact {} stage capability binding references unknown stage id {:?}",
                        ctx.path, binding.stage_id
                    ),
                );
                diagnostic.reason = Some(
                    if stage_ids.is_empty() {
                        "missing-stage-id"
                    } else {
                        "unknown-stage-id"
                    }
                    .to_string(),
                );
                diagnostic.source_span = Some(binding.source_span);
                diagnostic.section = Some("Stage Capability Bindings".to_string());
                out.diagnostics.push(diagnostic);
            }
        }
        out.model.stage_capability_bindings = Some(valid);
    }
}

fn read_population(r: &mut TableRead<'_>) {
    let table = r.table;
    let Some((extent, extent_line)) = r.out.population_extent else {
        if !r.out.extent_declared {
            r.out.diagnostics.push(err(
                "semantic.invalid-model-cell",
                table.line,
                "a population declares one frontmatter `extent`, closed or open",
            ));
        }
        return;
    };
    let mut members = Vec::new();
    for (line, cells) in &table.rows {
        let type_cell = r.cell(cells, "Type");
        let row = RowInput {
            line: *line,
            name: type_cell.to_string(),
            type_cell: type_cell.to_string(),
            mult_cell: String::new(),
            constraints_cell: String::new(),
            reference_only: false,
        };
        let (type_ref, lossy) = map_type(type_cell, &row, r.ctx, &mut r.out.diagnostics);
        let Some(type_ref) = type_ref else {
            continue;
        };
        if !r.fresh(type_cell, *line) {
            continue;
        }
        r.out.lossy |= lossy;
        members.push(PopulationMemberDecl {
            type_ref,
            source_span: r.span(*line),
        });
    }
    r.out.model.population = Some(PopulationDecl {
        extent,
        extent_span: r.span(extent_line),
        members,
    });
}

/// Transition reader rules: `from`/`to` name a state, `trigger` an
/// operation, `guard` an invariant clause of the same artifact. The state
/// check is skipped when the states table failed.
fn check_transitions(refs: ModelRefs<'_>, states_failed: bool, out: &mut ModelOutcome) {
    let Some(transitions) = &out.model.transitions else {
        return;
    };
    let states: Vec<&str> = out
        .model
        .states
        .iter()
        .flatten()
        .map(|s| s.value.as_str())
        .collect();
    let mut found = Vec::new();
    for t in transitions {
        let line = t.source_span.start_line;
        if !states_failed {
            for state in [&t.from, &t.to] {
                if !states.contains(&state.as_str()) {
                    found.push(err(
                        "semantic.unknown-state",
                        line,
                        format!("transition state {state} names no declared state"),
                    ));
                }
            }
        }
        if let Some(ops) = refs.operation_names {
            if !ops.contains(&t.trigger) {
                found.push(err(
                    "semantic.unknown-trigger",
                    line,
                    format!("transition trigger {} names no operation", t.trigger),
                ));
            }
        }
        if let (Some(guard), Some(clauses)) = (&t.guard, refs.clause_ids) {
            if !clauses.contains(guard) {
                found.push(err(
                    "semantic.dangling-clause-ref",
                    line,
                    format!("guard {guard} is declared by no invariant of this artifact"),
                ));
            }
        }
    }
    out.diagnostics.extend(found);
}

/// `Features` reader rules: each row names a declared field or operation of
/// the artifact, of its `Kind`, and each declared field and operation has a
/// row. A row whose kind, or whose other kind, is unavailable is not checked,
/// nor are the declarations of an unavailable kind. Runs only
/// when the table itself read without error.
fn check_features(refs: ModelRefs<'_>, out: &mut ModelOutcome) {
    let (Some(order), Some(header)) = (&out.model.feature_order, out.features_line) else {
        return;
    };
    let declared = |kind: FeatureKind| match kind {
        FeatureKind::Field => refs.field_names,
        FeatureKind::Operation => refs.operation_names,
    };
    let mut found = Vec::new();
    for entry in order {
        let line = entry.source_span.start_line;
        let Some(names) = declared(entry.kind) else {
            continue;
        };
        if names.contains(&entry.name) {
            continue;
        }
        let other = entry.kind.other();
        // The other kind is unavailable: the row cannot be told apart from a
        // mismatch, so it is not checked.
        let Some(other_names) = declared(other) else {
            continue;
        };
        if other_names.contains(&entry.name) {
            found.push(err(
                "semantic.feature-kind-mismatch",
                line,
                format!(
                    "feature {} is declared as a {other}, not a {}",
                    entry.name, entry.kind
                ),
            ));
        } else {
            found.push(err(
                "semantic.unknown-feature",
                line,
                format!(
                    "feature {} names no {} of this artifact",
                    entry.name, entry.kind
                ),
            ));
        }
    }
    // A declaration with a row of either kind is not missing: a row of the
    // wrong kind is already `feature-kind-mismatch`.
    for kind in [FeatureKind::Field, FeatureKind::Operation] {
        for name in declared(kind).into_iter().flatten() {
            if !order.iter().any(|e| &e.name == name) {
                found.push(err(
                    "semantic.missing-feature",
                    header,
                    format!("{kind} {name} has no row in the Features table"),
                ));
            }
        }
    }
    out.diagnostics.extend(found);
}

/// Whether `availability` makes the kind's declarations absent.
pub(crate) fn failed(availability: &KindAvailability) -> bool {
    availability.state == AvailabilityState::Unavailable
}
