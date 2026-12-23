//! Semantic module contract and declaration extraction (US-019, FR-069..FR-072).
//!
//! `contract` reads the module `semantic` block and reference-form
//! `data_schema` at load (FR-069); `resolver` compiles a module schema
//! against the embedded semantic-core bundle without touching the filesystem
//! or the network; `embedded` is the embedded bundle itself, sourced from
//! `agent-ix-semantic-schema` (a git dependency on `agent-ix/filament-core-data`)
//! rather than from a copy committed to this repository. Extraction
//! (FR-070..FR-072) lands in the sibling modules of Plan-003; `model` holds
//! the FR-075 model feature declarations and `systems` its systems-model
//! tables; `relations` the FR-076 relationships; `target` resolves the
//! reference cells both read.

pub mod clauses;
pub mod context;
pub mod contract;
pub mod decl;
pub mod embedded;
pub(crate) mod frontmatter_owned;
pub mod model;
pub mod properties;
pub mod python_entry;
pub mod record;
pub mod relations;
pub mod resolver;
pub mod scan;
pub mod surface;
pub mod systems;
pub(crate) mod target;
pub(crate) mod units;

pub use clauses::{
    extract_clauses, extract_operations, ClauseRef, ClausesOutcome, OperationDecl,
    OperationFailure, OperationSource, OperationsOutcome, SourceLocus,
};
pub use context::{
    BundleArtifact, BundleEntry, BundleIndex, ConstructReferences, ImportedArtifact,
    SemanticContext,
};
pub use contract::{
    read_semantic_block, reference_form, DataSchemaRef, SemanticFailure, SemanticModule,
    SemanticSeverity,
};
pub use decl::{
    Constraint, ConstraintKeyword, DecimalPolicy, EnumConstraintValue, FieldDecl, Multiplicity,
    NumericConstraintValue, TypeRef, TypeRefTarget,
};
pub use model::{
    AbstractDecl, DimensionDecl, DimensionTermDecl, EnumValueDecl, FeatureKind, FeatureOrderDecl,
    FieldFeatureDecl, IdentityDecl, MemberDecl, ModelDeclarations, OperationFrameDecl,
    PopulationDecl, PopulationExtent, PopulationMemberDecl, Presence, StageCapabilityBindingDecl,
    StepDecl, StepKind, SupertypeDecl, TermDecl, TransitionDecl, UnitDecl, UnknownFeatureKind,
    UnknownStepKind, ValueStageDecl, ValueStageOutcomeDecl,
};
pub use properties::{extract_fields, FieldsForm, FieldsOutcome};
pub use record::{record_key_owners, KeyOwner, RecordSource, RECORD_SECTIONS_TOKEN};
pub use relations::{
    EdgeVerb, LocatedRelation, RelationDecl, RelationSource, RelationVocabulary,
    LOCATED_RELATIONSHIPS_TOKEN, RELATIONSHIPS_TOKEN,
};
pub use resolver::{
    compile_documents, compile_module_schema, module_schema_documents, ResolvedSchema, SchemaSource,
};
pub use surface::{
    extract_semantic, Availability, DeclarationError, DeclarationRecord, RequiredSections,
    SemanticExtraction, SystemsRecord, SEMANTIC_FORMAT_VERSION,
    SEMANTIC_LOCATED_RELATIONS_FORMAT_VERSION, SEMANTIC_V1_SCHEMA,
};
pub use systems::{
    AllocationRecord, ConnectionDirection, ConnectionEnd, ConnectionRecord, PartRecord,
    PortDirection, PortRecord, SystemsDecl, UnknownConnectionDirection, UnknownPortDirection,
};

use serde::{Deserialize, Serialize};

/// Availability of one declaration kind (FR-072 Behavior).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AvailabilityState {
    Available,
    NotApplicable,
    Missing,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindAvailability {
    pub state: AvailabilityState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// True when the kind carries an entry the engine did not interpret
    /// (an unresolved placeholder, an unchecked clause language, opaque
    /// brace text) or the module declares `compatibility_posture:
    /// declared-lossy`.
    pub lossy: bool,
}

impl KindAvailability {
    pub fn available(lossy: bool) -> Self {
        Self {
            state: AvailabilityState::Available,
            reason: None,
            lossy,
        }
    }
    pub fn not_applicable() -> Self {
        Self {
            state: AvailabilityState::NotApplicable,
            reason: None,
            lossy: false,
        }
    }
    pub fn missing(reason: impl Into<String>) -> Self {
        Self {
            state: AvailabilityState::Missing,
            reason: Some(reason.into()),
            lossy: false,
        }
    }
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            state: AvailabilityState::Unavailable,
            reason: Some(reason.into()),
            lossy: false,
        }
    }
}

/// The code of a record that its schema or its declared rows refuse (FR-069).
pub(crate) const RECORD_INVALID: &str = "semantic.record-invalid";

/// One extraction diagnostic with its locus (FR-070/FR-071 Outputs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticDiagnostic {
    pub code: String,
    pub severity: SemanticSeverity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    /// Machine-readable sub-reason (`unknown-token`, `no-bundle-index`, …).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The span of the declaring line, on FR-075 refusals.
    #[serde(
        rename = "sourceSpan",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub source_span: Option<clauses::SourceLocus>,
    /// The resolved target's declaration locus for a typed reference refusal.
    #[serde(
        rename = "targetSpan",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub target_span: Option<clauses::SourceLocus>,
    /// The section holding the declaration, on FR-075 refusals:
    /// `frontmatter`, `preamble`, a `##` heading, or `Operations / <name>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

impl SemanticDiagnostic {
    pub fn new(
        code: &str,
        severity: SemanticSeverity,
        line: usize,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.to_string(),
            severity,
            message: message.into(),
            line: Some(line),
            column: Some(1),
            reason: None,
            source_span: None,
            target_span: None,
            section: None,
        }
    }
    pub fn with_reason(mut self, reason: &str) -> Self {
        self.reason = Some(reason.to_string());
        self
    }
    pub fn is_error(&self) -> bool {
        self.severity == SemanticSeverity::Error
    }
}

/// One successfully resolved cross-module reference, with the source row
/// that authored it and the declaration that supplied its target identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedReference {
    pub identity: String,
    pub reference_span: clauses::SourceLocus,
    pub target_span: clauses::SourceLocus,
}
